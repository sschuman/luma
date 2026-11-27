use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Expr, Parameter, Statement};
use crate::parser::Parser;

pub fn resolve(path: &Path, source: &str) -> Result<Vec<Statement>, String> {
    let path = path
        .canonicalize()
        .map_err(|error| format!("could not resolve '{}': {error}", path.display()))?;
    let mut parser = Parser::with_source_path(source, &path)
        .map_err(|error| format!("{}:{error}", path.display()))?;
    let statements = parser
        .parse()
        .map_err(|error| format!("{}:{error}", path.display()))?;
    let mut loader = ModuleLoader {
        next_module_id: 0,
        expanded: HashSet::new(),
        loading: Vec::new(),
        prefixes: HashMap::new(),
    };
    loader.expand_file(&path, statements, None)
}

struct ModuleLoader {
    next_module_id: usize,
    expanded: HashSet<PathBuf>,
    loading: Vec<PathBuf>,
    prefixes: HashMap<PathBuf, String>,
}

impl ModuleLoader {
    fn expand_file(
        &mut self,
        path: &Path,
        statements: Vec<Statement>,
        prefix: Option<&str>,
    ) -> Result<Vec<Statement>, String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let mut aliases = HashMap::new();
        let mut imports = Vec::new();
        let mut body = Vec::new();
        let mut saw_body = false;

        for statement in statements {
            let (location, statement) = match statement {
                Statement::Located(location, statement) => (Some(location), *statement),
                statement => (None, statement),
            };
            match statement {
                Statement::Import(module) if !saw_body => {
                    if is_standard_module(&module) {
                        aliases.insert(module.clone(), None);
                        imports.push(wrap(location, Statement::Import(module)));
                    } else {
                        let (module_prefix, module_statements) = self
                            .load_module(&module, parent)
                            .map_err(|error| format_at(location.as_ref(), error))?;
                        aliases.insert(module, Some(module_prefix));
                        imports.extend(module_statements);
                    }
                }
                Statement::FromImport(module, names) if !saw_body => {
                    if is_standard_module(&module) {
                        if let Some(prefix) = prefix {
                            aliases.insert(module.clone(), None);
                            imports.push(wrap(location.clone(), Statement::Import(module.clone())));
                            imports.extend(names.into_iter().map(|name| {
                                wrap(
                                    location.clone(),
                                    Statement::Let(
                                        prefix_name(prefix, &name),
                                        None,
                                        Expr::Member(
                                            Box::new(Expr::Identifier(module.clone())),
                                            name,
                                        ),
                                    ),
                                )
                            }));
                        } else {
                            imports.push(wrap(location, Statement::FromImport(module, names)));
                        }
                    } else {
                        let (module_prefix, module_statements) = self
                            .load_module(&module, parent)
                            .map_err(|error| format_at(location.as_ref(), error))?;
                        imports.extend(module_statements);
                        imports.extend(names.into_iter().map(|name| {
                            let imported = Expr::Identifier(prefix_name(&module_prefix, &name));
                            let name =
                                prefix.map_or(name.clone(), |prefix| prefix_name(prefix, &name));
                            wrap(location.clone(), Statement::Let(name, None, imported))
                        }));
                    }
                }
                Statement::Import(_) | Statement::FromImport(_, _) if saw_body => {
                    let location = location.unwrap_or(crate::ast::SourceLocation {
                        source_path: None,
                        line: 1,
                        column: 1,
                    });
                    return Err(
                        location.format_error("imports must appear before other statements")
                    );
                }
                statement => {
                    saw_body = true;
                    let statement = self
                        .rewrite_statement(statement, prefix, &aliases)
                        .map_err(|error| format_at(location.as_ref(), error))?;
                    body.push(wrap(location, statement));
                }
            }
        }

        imports.extend(body);
        Ok(imports)
    }

    fn load_module(
        &mut self,
        module: &str,
        importer_directory: &Path,
    ) -> Result<(String, Vec<Statement>), String> {
        if module.contains('.') {
            return Err(format!(
                "nested module paths are not supported yet: '{module}'"
            ));
        }
        let module_path = importer_directory.join(format!("{module}.luma"));
        let canonical_path = module_path.canonicalize().map_err(|error| {
            format!(
                "could not find module '{module}' at '{}': {error}",
                module_path.display()
            )
        })?;

        if self.loading.contains(&canonical_path) {
            let mut cycle: Vec<_> = self
                .loading
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            cycle.push(canonical_path.display().to_string());
            return Err(format!("circular module import: {}", cycle.join(" -> ")));
        }

        let prefix = if let Some(prefix) = self.prefixes.get(&canonical_path) {
            prefix.clone()
        } else {
            let prefix = format!("\0luma_module_{}::", self.next_module_id);
            self.next_module_id += 1;
            self.prefixes.insert(canonical_path.clone(), prefix.clone());
            prefix
        };
        if self.expanded.contains(&canonical_path) {
            return Ok((prefix, Vec::new()));
        }

        self.loading.push(canonical_path.clone());
        let result = (|| {
            let source = fs::read_to_string(&canonical_path).map_err(|error| {
                format!(
                    "could not read module '{}': {error}",
                    canonical_path.display()
                )
            })?;
            let mut parser = Parser::with_source_path(&source, &canonical_path)
                .map_err(|error| format!("{}:{error}", canonical_path.display()))?;
            let statements = parser
                .parse()
                .map_err(|error| format!("{}:{error}", canonical_path.display()))?;
            self.expand_file(&canonical_path, statements, Some(&prefix))
        })();
        self.loading.pop();
        let statements = result?;
        self.expanded.insert(canonical_path);
        Ok((prefix, statements))
    }

    fn rewrite_statement(
        &self,
        statement: Statement,
        prefix: Option<&str>,
        aliases: &HashMap<String, Option<String>>,
    ) -> Result<Statement, String> {
        Ok(match statement {
            Statement::Located(location, statement) => Statement::Located(
                location,
                Box::new(self.rewrite_statement(*statement, prefix, aliases)?),
            ),
            Statement::Import(_) | Statement::FromImport(_, _) => {
                return Err("imports are only supported at module scope".to_string());
            }
            Statement::Let(name, annotation, expression) => Statement::Let(
                prefix.map_or(name.clone(), |prefix| prefix_name(prefix, &name)),
                annotation,
                self.rewrite_expression(expression, prefix, aliases)?,
            ),
            Statement::Expression(expression) => {
                Statement::Expression(self.rewrite_expression(expression, prefix, aliases)?)
            }
            Statement::Print(expression) => {
                Statement::Print(self.rewrite_expression(expression, prefix, aliases)?)
            }
            Statement::Block(statements) => Statement::Block(
                statements
                    .into_iter()
                    .map(|statement| self.rewrite_statement(statement, prefix, aliases))
                    .collect::<Result<_, _>>()?,
            ),
            Statement::If(condition, then_branch, else_branch) => Statement::If(
                self.rewrite_expression(condition, prefix, aliases)?,
                Box::new(self.rewrite_statement(*then_branch, prefix, aliases)?),
                else_branch
                    .map(|branch| {
                        self.rewrite_statement(*branch, prefix, aliases)
                            .map(Box::new)
                    })
                    .transpose()?,
            ),
            Statement::While(condition, body) => Statement::While(
                self.rewrite_expression(condition, prefix, aliases)?,
                Box::new(self.rewrite_statement(*body, prefix, aliases)?),
            ),
            Statement::Function(name, parameters, return_type, body) => Statement::Function(
                prefix.map_or(name.clone(), |prefix| prefix_name(prefix, &name)),
                parameters
                    .into_iter()
                    .map(|parameter| self.rewrite_parameter(parameter, prefix))
                    .collect(),
                return_type,
                body.into_iter()
                    .map(|statement| self.rewrite_statement(statement, prefix, aliases))
                    .collect::<Result<_, _>>()?,
            ),
            Statement::Return(expression) => {
                Statement::Return(self.rewrite_expression(expression, prefix, aliases)?)
            }
        })
    }

    fn rewrite_parameter(&self, mut parameter: Parameter, prefix: Option<&str>) -> Parameter {
        if let Some(prefix) = prefix {
            parameter.name = prefix_name(prefix, &parameter.name);
        }
        parameter
    }

    fn rewrite_expression(
        &self,
        expression: Expr,
        prefix: Option<&str>,
        aliases: &HashMap<String, Option<String>>,
    ) -> Result<Expr, String> {
        Ok(match expression {
            Expr::Literal(value) => Expr::Literal(value),
            Expr::Identifier(name) => {
                if let Some(module_prefix) = aliases.get(&name) {
                    if module_prefix.is_some() {
                        return Err(format!("module '{name}' must be accessed through a member"));
                    }
                    Expr::Identifier(name)
                } else {
                    Expr::Identifier(
                        prefix.map_or(name.clone(), |prefix| prefix_name(prefix, &name)),
                    )
                }
            }
            Expr::Unary(operator, expression) => Expr::Unary(
                operator,
                Box::new(self.rewrite_expression(*expression, prefix, aliases)?),
            ),
            Expr::Binary(left, operator, right) => Expr::Binary(
                Box::new(self.rewrite_expression(*left, prefix, aliases)?),
                operator,
                Box::new(self.rewrite_expression(*right, prefix, aliases)?),
            ),
            Expr::Assign(name, expression) => Expr::Assign(
                prefix.map_or(name.clone(), |prefix| prefix_name(prefix, &name)),
                Box::new(self.rewrite_expression(*expression, prefix, aliases)?),
            ),
            Expr::Call(callee, arguments) => Expr::Call(
                Box::new(self.rewrite_expression(*callee, prefix, aliases)?),
                arguments
                    .into_iter()
                    .map(|argument| self.rewrite_expression(argument, prefix, aliases))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Member(object, name) => match *object {
                Expr::Identifier(module) => match aliases.get(&module) {
                    Some(Some(module_prefix)) => {
                        Expr::Identifier(prefix_name(module_prefix, &name))
                    }
                    Some(None) => Expr::Member(Box::new(Expr::Identifier(module)), name),
                    None => {
                        return Err(format!("undefined module '{module}'"));
                    }
                },
                object => Expr::Member(
                    Box::new(self.rewrite_expression(object, prefix, aliases)?),
                    name,
                ),
            },
        })
    }
}

fn is_standard_module(module: &str) -> bool {
    matches!(module, "math" | "text")
}

fn prefix_name(prefix: &str, name: &str) -> String {
    format!("{prefix}{name}")
}

fn wrap(location: Option<crate::ast::SourceLocation>, statement: Statement) -> Statement {
    match location {
        Some(location) => Statement::Located(location, Box::new(statement)),
        None => statement,
    }
}

fn format_at(location: Option<&crate::ast::SourceLocation>, error: String) -> String {
    if has_source_path_diagnostic(&error) {
        return error;
    }
    match location {
        Some(location) => location.format_error(&error),
        None => error,
    }
}

fn has_source_path_diagnostic(error: &str) -> bool {
    let Some((location, _)) = error.split_once(": ") else {
        return false;
    };
    let Some((path_and_line, column)) = location.rsplit_once(':') else {
        return false;
    };
    let Some((path, line)) = path_and_line.rsplit_once(':') else {
        return false;
    };
    (path.contains('/') || path.contains('\\'))
        && line.parse::<usize>().is_ok()
        && column.parse::<usize>().is_ok()
}
