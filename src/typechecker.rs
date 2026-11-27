use std::collections::HashMap;

use crate::ast::{BinaryOp, Expr, Parameter, SourceLocation, Statement, Type, UnaryOp, Value};

#[derive(Clone)]
struct ReturnContext {
    annotation: Option<Type>,
    inferred: Option<Type>,
}

#[derive(Clone)]
pub struct TypeChecker {
    scopes: Vec<HashMap<String, Type>>,
    returns: Vec<ReturnContext>,
    last_location: Option<SourceLocation>,
}

impl TypeChecker {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            returns: Vec::new(),
            last_location: None,
        }
    }

    pub fn check(&mut self, statements: &[Statement]) -> Result<(), String> {
        let mut candidate = self.clone();
        candidate.last_location = None;
        match candidate.check_statements(statements) {
            Ok(()) => {
                *self = candidate;
                Ok(())
            }
            Err(error) => match candidate.last_location {
                Some(location) => Err(location.format_error(&error)),
                None => Err(error),
            },
        }
    }

    fn check_statements(&mut self, statements: &[Statement]) -> Result<(), String> {
        for statement in statements {
            if let Statement::Function(name, params, return_type, _) = statement.kind() {
                let signature = Type::Function(
                    params.iter().map(parameter_type).collect(),
                    Box::new(return_type.clone().unwrap_or(Type::Unknown)),
                );
                self.scopes
                    .last_mut()
                    .unwrap()
                    .insert(name.clone(), signature);
            }
        }

        for statement in statements {
            self.check_statement(statement)?;
        }
        Ok(())
    }

    fn check_statement(&mut self, statement: &Statement) -> Result<(), String> {
        if let Statement::Located(location, statement) = statement {
            self.last_location = Some(location.clone());
            return self.check_statement(statement);
        }
        match statement {
            Statement::Located(..) => unreachable!("located statements are handled above"),
            Statement::Import(module) => {
                if !is_standard_module(module) {
                    return Err(format!("unknown module '{module}'"));
                }
                self.scopes
                    .last_mut()
                    .unwrap()
                    .insert(module.clone(), Type::Module(module.clone()));
            }
            Statement::FromImport(module, names) => {
                if !is_standard_module(module) {
                    return Err(format!("unknown module '{module}'"));
                }
                for name in names {
                    let ty = module_member_type(module, name)
                        .ok_or_else(|| format!("module '{module}' has no member '{name}'"))?;
                    self.scopes.last_mut().unwrap().insert(name.clone(), ty);
                }
            }
            Statement::Let(name, annotation, initializer) => {
                let actual = self.check_expression(initializer)?;
                let ty = if let Some(expected) = annotation {
                    self.require_compatible(expected, &actual, "variable initializer")?;
                    expected.clone()
                } else {
                    actual
                };
                self.scopes.last_mut().unwrap().insert(name.clone(), ty);
            }
            Statement::Expression(expression) | Statement::Print(expression) => {
                self.check_expression(expression)?;
            }
            Statement::Block(statements) => self.check_statements(statements)?,
            Statement::If(condition, then_branch, else_branch) => {
                let condition_type = self.check_expression(condition)?;
                self.require_condition(&condition_type)?;
                let before = self.scopes.clone();
                let then_returns = statement_always_returns(then_branch);
                self.check_statement(then_branch)?;
                let then_scopes = self.scopes.clone();
                self.scopes = before.clone();
                if let Some(else_branch) = else_branch {
                    let else_returns = statement_always_returns(else_branch);
                    self.check_statement(else_branch)?;
                    let else_scopes = self.scopes.clone();
                    self.scopes = match (then_returns, else_returns) {
                        (true, false) => else_scopes,
                        (false, true) => then_scopes,
                        (true, true) => before,
                        (false, false) => merge_scopes(&then_scopes, &else_scopes),
                    };
                } else if then_returns {
                    self.scopes = before;
                } else {
                    self.scopes = merge_scopes(&then_scopes, &before);
                }
            }
            Statement::While(condition, body) => {
                let condition_type = self.check_expression(condition)?;
                self.require_condition(&condition_type)?;
                let before = self.scopes.clone();
                let body_returns = statement_always_returns(body);
                self.check_statement(body)?;
                self.scopes = if body_returns {
                    before
                } else {
                    merge_scopes(&before, &self.scopes)
                };
            }
            Statement::Function(name, params, return_type, body) => {
                self.check_function(name, params, return_type, body)?;
            }
            Statement::Return(expression) => {
                let actual = self.check_expression(expression)?;
                let context = self
                    .returns
                    .last_mut()
                    .ok_or_else(|| "return outside a function".to_string())?;
                if let Some(expected) = &context.annotation {
                    ensure_compatible(expected, &actual, "return value")?;
                } else {
                    context.inferred = Some(match context.inferred.take() {
                        Some(previous) => merge_types(previous, actual),
                        None => actual,
                    });
                }
            }
        }
        Ok(())
    }

    fn check_function(
        &mut self,
        name: &str,
        params: &[Parameter],
        return_type: &Option<Type>,
        body: &[Statement],
    ) -> Result<(), String> {
        self.scopes.push(HashMap::new());
        for parameter in params {
            self.scopes
                .last_mut()
                .unwrap()
                .insert(parameter.name.clone(), parameter_type(parameter));
        }
        self.returns.push(ReturnContext {
            annotation: return_type.clone(),
            inferred: None,
        });
        self.check_statements(body)?;
        let context = self.returns.pop().unwrap();
        self.scopes.pop();

        let result_type = if let Some(annotation) = return_type {
            if *annotation != Type::Unit && !always_returns(body) {
                return Err(format!(
                    "function '{name}' may finish without returning {annotation}"
                ));
            }
            annotation.clone()
        } else if always_returns(body) {
            context.inferred.unwrap_or(Type::Unit)
        } else {
            match context.inferred {
                Some(inferred) => merge_types(inferred, Type::Unit),
                None => Type::Unit,
            }
        };

        let signature = Type::Function(
            params.iter().map(parameter_type).collect(),
            Box::new(result_type),
        );
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), signature);
        Ok(())
    }

    fn check_expression(&mut self, expression: &Expr) -> Result<Type, String> {
        match expression {
            Expr::Literal(Value::Number(_)) => Ok(Type::Number),
            Expr::Literal(Value::Boolean(_)) => Ok(Type::Boolean),
            Expr::Literal(Value::String(_)) => Ok(Type::String),
            Expr::Literal(Value::Unit) => Ok(Type::Unit),
            Expr::Identifier(name) => self.lookup(name),
            Expr::Assign(name, expression) => {
                let value_type = self.check_expression(expression)?;
                self.assign(name, value_type.clone())?;
                Ok(value_type)
            }
            Expr::Unary(operator, expression) => {
                let operand = self.check_expression(expression)?;
                match operator {
                    UnaryOp::Minus => {
                        self.require_compatible(&Type::Number, &operand, "unary '-'")?;
                        Ok(Type::Number)
                    }
                    UnaryOp::Not => Ok(Type::Boolean),
                }
            }
            Expr::Binary(left, operator, right) => {
                let left_type = self.check_expression(left)?;
                let right_type = self.check_expression(right)?;
                self.check_binary(*operator, left_type, right_type)
            }
            Expr::Call(callee, arguments) => {
                let callee_type = self.check_expression(callee)?;
                let argument_types = arguments
                    .iter()
                    .map(|argument| self.check_expression(argument))
                    .collect::<Result<Vec<_>, _>>()?;
                match callee_type {
                    Type::Function(params, result) => {
                        if params.len() != argument_types.len() {
                            return Err(format!(
                                "function expects {} arguments, got {}",
                                params.len(),
                                argument_types.len()
                            ));
                        }
                        for (expected, actual) in params.iter().zip(&argument_types) {
                            self.require_compatible(expected, actual, "function argument")?;
                        }
                        Ok(*result)
                    }
                    Type::Unknown => Ok(Type::Unknown),
                    actual => Err(format!("cannot call a value of type {actual}")),
                }
            }
            Expr::Member(object, name) => match self.check_expression(object)? {
                Type::Module(module) => module_member_type(&module, name)
                    .ok_or_else(|| format!("module '{module}' has no member '{name}'")),
                actual => Err(format!("cannot access member '{name}' on {actual}")),
            },
        }
    }

    fn check_binary(&self, operator: BinaryOp, left: Type, right: Type) -> Result<Type, String> {
        match operator {
            BinaryOp::Add => match (&left, &right) {
                (Type::Number, Type::Number) => Ok(Type::Number),
                (Type::String, Type::String) => Ok(Type::String),
                (Type::Unknown, _) | (_, Type::Unknown) => Ok(Type::Unknown),
                _ => Err(format!("operator '+' cannot combine {left} and {right}")),
            },
            BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide => {
                self.require_compatible(&Type::Number, &left, "numeric operator")?;
                self.require_compatible(&Type::Number, &right, "numeric operator")?;
                Ok(Type::Number)
            }
            BinaryOp::Equal | BinaryOp::NotEqual => {
                ensure_compatible(&left, &right, "equality comparison")?;
                Ok(Type::Boolean)
            }
            BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => {
                self.require_compatible(&Type::Number, &left, "comparison")?;
                self.require_compatible(&Type::Number, &right, "comparison")?;
                Ok(Type::Boolean)
            }
        }
    }

    fn require_condition(&self, actual: &Type) -> Result<(), String> {
        self.require_compatible(&Type::Boolean, actual, "condition")
    }

    fn require_compatible(
        &self,
        expected: &Type,
        actual: &Type,
        context: &str,
    ) -> Result<(), String> {
        ensure_compatible(expected, actual, context)
    }

    fn lookup(&self, name: &str) -> Result<Type, String> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).cloned())
            .ok_or_else(|| format!("undefined name '{name}'"))
    }

    fn assign(&mut self, name: &str, value_type: Type) -> Result<(), String> {
        if let Some(index) = self
            .scopes
            .iter()
            .rposition(|scope| scope.contains_key(name))
        {
            let existing = self.scopes[index].get(name).unwrap().clone();
            ensure_compatible(&existing, &value_type, "assignment")?;
            let inferred = if existing == Type::Unknown {
                value_type
            } else {
                existing
            };
            self.scopes[index].insert(name.to_string(), inferred);
        } else {
            self.scopes
                .last_mut()
                .unwrap()
                .insert(name.to_string(), value_type);
        }
        Ok(())
    }
}

fn parameter_type(parameter: &Parameter) -> Type {
    parameter.annotation.clone().unwrap_or(Type::Unknown)
}

fn is_standard_module(module: &str) -> bool {
    matches!(module, "math" | "text")
}

fn module_member_type(module: &str, name: &str) -> Option<Type> {
    let (params, result) = match (module, name) {
        ("math", "abs" | "sqrt" | "floor" | "ceil") => (vec![Type::Number], Type::Number),
        ("text", "len") => (vec![Type::String], Type::Number),
        ("text", "upper" | "lower") => (vec![Type::String], Type::String),
        _ => return None,
    };
    Some(Type::Function(params, Box::new(result)))
}

fn ensure_compatible(expected: &Type, actual: &Type, context: &str) -> Result<(), String> {
    if expected == actual || *expected == Type::Unknown || *actual == Type::Unknown {
        Ok(())
    } else {
        Err(format!("{context} has type {actual}, expected {expected}"))
    }
}

fn merge_types(left: Type, right: Type) -> Type {
    match (left, right) {
        (Type::Unknown, other) | (other, Type::Unknown) => other,
        (left, right) if left == right => left,
        _ => Type::Unknown,
    }
}

fn merge_scopes(
    left: &[HashMap<String, Type>],
    right: &[HashMap<String, Type>],
) -> Vec<HashMap<String, Type>> {
    left.iter()
        .zip(right)
        .map(|(left_scope, right_scope)| {
            left_scope
                .iter()
                .filter_map(|(name, left_type)| {
                    right_scope.get(name).map(|right_type| {
                        (
                            name.clone(),
                            if left_type == right_type {
                                left_type.clone()
                            } else {
                                Type::Unknown
                            },
                        )
                    })
                })
                .collect()
        })
        .collect()
}

fn always_returns(statements: &[Statement]) -> bool {
    statements.iter().any(statement_always_returns)
}

fn statement_always_returns(statement: &Statement) -> bool {
    match statement.kind() {
        Statement::Located(_, statement) => statement_always_returns(statement),
        Statement::Return(_) => true,
        Statement::Block(body) => always_returns(body),
        Statement::If(_, then_branch, Some(else_branch)) => {
            statement_always_returns(then_branch) && statement_always_returns(else_branch)
        }
        _ => false,
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Type::Number => write!(formatter, "number"),
            Type::Boolean => write!(formatter, "bool"),
            Type::String => write!(formatter, "string"),
            Type::Unit => write!(formatter, "unit"),
            Type::Unknown => write!(formatter, "unknown"),
            Type::Module(name) => write!(formatter, "module {name}"),
            Type::Function(params, result) => {
                write!(formatter, "function(")?;
                for (index, parameter) in params.iter().enumerate() {
                    if index > 0 {
                        write!(formatter, ", ")?;
                    }
                    write!(formatter, "{parameter}")?;
                }
                write!(formatter, ") -> {result}")
            }
        }
    }
}
