use crate::ast::{BinaryOp, Expr, Parameter, SourceLocation, Statement, Type, UnaryOp, Value};
use crate::lexer::Lexer;
use crate::token::Token;
use std::path::Path;

pub struct Parser {
    lexer: Lexer,
    current: Token,
    next: Token,
    current_location: (usize, usize),
    next_location: (usize, usize),
    source_path: Option<String>,
}

impl Parser {
    pub fn new(source: &str) -> Result<Self, String> {
        Self::new_inner(source, None)
    }

    pub fn with_source_path(source: &str, path: &Path) -> Result<Self, String> {
        Self::new_inner(source, Some(path.display().to_string()))
    }

    fn new_inner(source: &str, source_path: Option<String>) -> Result<Self, String> {
        let mut lexer = Lexer::new(source);
        let (current, line, column) = lexer.next_token()?;
        let (next, next_line, next_column) = lexer.next_token()?;
        Ok(Self {
            lexer,
            current,
            next,
            current_location: (line, column),
            next_location: (next_line, next_column),
            source_path,
        })
    }

    pub fn parse(&mut self) -> Result<Vec<Statement>, String> {
        let mut statements = Vec::new();
        self.skip_newlines()?;
        while self.current != Token::Eof {
            statements.push(self.statement()?);
            self.skip_newlines()?;
        }
        Ok(statements)
    }

    fn advance(&mut self) -> Result<(), String> {
        let (next, line, column) = self.lexer.next_token()?;
        self.current = std::mem::replace(&mut self.next, next);
        self.current_location = self.next_location;
        self.next_location = (line, column);
        Ok(())
    }

    fn error(&self, message: &str) -> String {
        let (line, column) = self.current_location;
        format!("{line}:{column}: {message}")
    }

    fn error_at(&self, location: (usize, usize), message: &str) -> String {
        format!("{}:{}: {message}", location.0, location.1)
    }

    fn matches(&mut self, token: Token) -> Result<bool, String> {
        if self.current == token {
            self.advance()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn consume(&mut self, token: Token, message: &str) -> Result<(), String> {
        if self.current == token {
            self.advance()
        } else {
            Err(self.error(message))
        }
    }

    fn skip_newlines(&mut self) -> Result<(), String> {
        while self.matches(Token::Newline)? {}
        Ok(())
    }

    fn statement(&mut self) -> Result<Statement, String> {
        let location = SourceLocation {
            source_path: self.source_path.clone(),
            line: self.current_location.0,
            column: self.current_location.1,
        };
        let statement = if matches!(self.current, Token::Identifier(_)) && self.next == Token::Colon
        {
            self.annotated_assignment()?
        } else {
            match self.current {
                Token::Let => self.let_statement()?,
                Token::Fn => self.function_statement()?,
                Token::Import => self.import_statement()?,
                Token::From => self.parse_from_import_statement()?,
                Token::If => self.if_statement()?,
                Token::While => self.while_statement()?,
                Token::Return => self.return_statement()?,
                Token::Print => self.print_statement()?,
                _ => self.expression_statement()?,
            }
        };
        Ok(Statement::Located(location, Box::new(statement)))
    }

    fn let_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let name = self.identifier("expected variable name")?;
        let annotation = if self.matches(Token::Colon)? {
            Some(self.type_annotation()?)
        } else {
            None
        };
        self.consume(Token::Equal, "expected '=' after variable name")?;
        let value = self.expression()?;
        self.finish_line()?;
        Ok(Statement::Let(name, annotation, value))
    }

    fn annotated_assignment(&mut self) -> Result<Statement, String> {
        let name = self.identifier("expected variable name")?;
        self.consume(Token::Colon, "expected ':' after variable name")?;
        let annotation = self.type_annotation()?;
        self.consume(Token::Equal, "expected '=' after type annotation")?;
        let value = self.expression()?;
        self.finish_line()?;
        Ok(Statement::Let(name, Some(annotation), value))
    }

    fn function_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let name = self.identifier("expected function name")?;
        self.consume(Token::LeftParen, "expected '(' after function name")?;
        let mut params = Vec::new();
        if self.current != Token::RightParen {
            loop {
                let name = self.identifier("expected parameter name")?;
                let annotation = if self.matches(Token::Colon)? {
                    Some(self.type_annotation()?)
                } else {
                    None
                };
                params.push(Parameter { name, annotation });
                if !self.matches(Token::Comma)? {
                    break;
                }
            }
        }
        self.consume(Token::RightParen, "expected ')' after parameters")?;
        let return_type = if self.matches(Token::Arrow)? {
            Some(self.type_annotation()?)
        } else {
            None
        };
        let body = self.suite()?;
        Ok(Statement::Function(name, params, return_type, body))
    }

    fn import_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let module = self.module_name()?;
        self.finish_line()?;
        Ok(Statement::Import(module))
    }

    fn parse_from_import_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let module = self.module_name()?;
        self.consume(Token::Import, "expected 'import' after module name")?;
        let mut names = vec![self.identifier("expected imported name")?];
        while self.matches(Token::Comma)? {
            names.push(self.identifier("expected imported name")?);
        }
        self.finish_line()?;
        Ok(Statement::FromImport(module, names))
    }

    fn module_name(&mut self) -> Result<String, String> {
        let mut module = self.identifier("expected module name")?;
        while self.matches(Token::Dot)? {
            module.push('.');
            module.push_str(&self.identifier("expected module name after '.'")?);
        }
        Ok(module)
    }

    fn if_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        self.conditional_tail()
    }

    fn conditional_tail(&mut self) -> Result<Statement, String> {
        let condition = self.expression()?;
        let then_branch = Box::new(Statement::Block(self.suite()?));
        let else_branch = if self.matches(Token::Elif)? {
            Some(Box::new(self.conditional_tail()?))
        } else if self.matches(Token::Else)? {
            Some(Box::new(Statement::Block(self.suite()?)))
        } else {
            None
        };
        Ok(Statement::If(condition, then_branch, else_branch))
    }

    fn while_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let condition = self.expression()?;
        let body = Box::new(Statement::Block(self.suite()?));
        Ok(Statement::While(condition, body))
    }

    fn return_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let value = if matches!(self.current, Token::Newline | Token::Dedent | Token::Eof) {
            Expr::Literal(Value::Unit)
        } else {
            self.expression()?
        };
        self.finish_line()?;
        Ok(Statement::Return(value))
    }

    fn print_statement(&mut self) -> Result<Statement, String> {
        self.advance()?;
        let value = self.expression()?;
        self.finish_line()?;
        Ok(Statement::Print(value))
    }

    fn suite(&mut self) -> Result<Vec<Statement>, String> {
        self.consume(Token::Colon, "expected ':' before indented block")?;
        self.consume(Token::Newline, "expected a newline after ':'")?;
        self.consume(Token::Indent, "expected an indented block")?;
        let mut statements = Vec::new();
        self.skip_newlines()?;
        while self.current != Token::Dedent && self.current != Token::Eof {
            statements.push(self.statement()?);
            self.skip_newlines()?;
        }
        self.consume(Token::Dedent, "expected end of indented block")?;
        if statements.is_empty() {
            return Err(self.error("indented block cannot be empty"));
        }
        Ok(statements)
    }

    fn expression_statement(&mut self) -> Result<Statement, String> {
        let expression = self.expression()?;
        self.finish_line()?;
        Ok(Statement::Expression(expression))
    }

    fn finish_line(&mut self) -> Result<(), String> {
        match self.current {
            Token::Newline => self.advance(),
            Token::Dedent | Token::Eof => Ok(()),
            _ => Err(self.error("expected end of line")),
        }
    }

    fn identifier(&mut self, message: &str) -> Result<String, String> {
        match &self.current {
            Token::Identifier(name) => {
                let name = name.clone();
                self.advance()?;
                Ok(name)
            }
            _ => Err(self.error(message)),
        }
    }

    fn type_annotation(&mut self) -> Result<Type, String> {
        let location = self.current_location;
        let name = self.identifier("expected type name")?;
        match name.as_str() {
            "number" | "float" | "int" => Ok(Type::Number),
            "bool" | "boolean" => Ok(Type::Boolean),
            "string" | "str" => Ok(Type::String),
            "unit" | "none" => Ok(Type::Unit),
            _ => Err(self.error_at(location, &format!("unknown type '{name}'"))),
        }
    }

    fn expression(&mut self) -> Result<Expr, String> {
        self.assignment()
    }

    fn assignment(&mut self) -> Result<Expr, String> {
        let expr = self.equality()?;
        let assignment_location = self.current_location;
        if self.matches(Token::Equal)? {
            let value = self.assignment()?;
            if let Expr::Identifier(name) = expr {
                return Ok(Expr::Assign(name, Box::new(value)));
            }
            return Err(self.error_at(assignment_location, "invalid assignment target"));
        }
        Ok(expr)
    }

    fn equality(&mut self) -> Result<Expr, String> {
        let mut expr = self.comparison()?;
        loop {
            let operator = match self.current {
                Token::EqualEqual => BinaryOp::Equal,
                Token::BangEqual => BinaryOp::NotEqual,
                _ => break,
            };
            self.advance()?;
            expr = Expr::Binary(Box::new(expr), operator, Box::new(self.comparison()?));
        }
        Ok(expr)
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let mut expr = self.term()?;
        loop {
            let operator = match self.current {
                Token::Less => BinaryOp::Less,
                Token::LessEqual => BinaryOp::LessEqual,
                Token::Greater => BinaryOp::Greater,
                Token::GreaterEqual => BinaryOp::GreaterEqual,
                _ => break,
            };
            self.advance()?;
            expr = Expr::Binary(Box::new(expr), operator, Box::new(self.term()?));
        }
        Ok(expr)
    }

    fn term(&mut self) -> Result<Expr, String> {
        let mut expr = self.factor()?;
        loop {
            let operator = match self.current {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Subtract,
                _ => break,
            };
            self.advance()?;
            expr = Expr::Binary(Box::new(expr), operator, Box::new(self.factor()?));
        }
        Ok(expr)
    }

    fn factor(&mut self) -> Result<Expr, String> {
        let mut expr = self.unary()?;
        loop {
            let operator = match self.current {
                Token::Star => BinaryOp::Multiply,
                Token::Slash => BinaryOp::Divide,
                _ => break,
            };
            self.advance()?;
            expr = Expr::Binary(Box::new(expr), operator, Box::new(self.unary()?));
        }
        Ok(expr)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.matches(Token::Bang)? {
            Ok(Expr::Unary(UnaryOp::Not, Box::new(self.unary()?)))
        } else if self.matches(Token::Minus)? {
            Ok(Expr::Unary(UnaryOp::Minus, Box::new(self.unary()?)))
        } else {
            self.call()
        }
    }

    fn call(&mut self) -> Result<Expr, String> {
        let mut expr = self.primary()?;
        loop {
            if self.matches(Token::Dot)? {
                let name = self.identifier("expected member name after '.'")?;
                expr = Expr::Member(Box::new(expr), name);
            } else if self.matches(Token::LeftParen)? {
                let mut arguments = Vec::new();
                if self.current != Token::RightParen {
                    loop {
                        arguments.push(self.expression()?);
                        if !self.matches(Token::Comma)? {
                            break;
                        }
                    }
                }
                self.consume(Token::RightParen, "expected ')' after arguments")?;
                expr = Expr::Call(Box::new(expr), arguments);
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match &self.current {
            Token::Number(value) => {
                let value = *value;
                self.advance()?;
                Ok(Expr::Literal(Value::Number(value)))
            }
            Token::String(value) => {
                let value = value.clone();
                self.advance()?;
                Ok(Expr::Literal(Value::String(value)))
            }
            Token::True => {
                self.advance()?;
                Ok(Expr::Literal(Value::Boolean(true)))
            }
            Token::False => {
                self.advance()?;
                Ok(Expr::Literal(Value::Boolean(false)))
            }
            Token::Identifier(name) => {
                let name = name.clone();
                self.advance()?;
                Ok(Expr::Identifier(name))
            }
            Token::LeftParen => {
                self.advance()?;
                let expr = self.expression()?;
                self.consume(Token::RightParen, "expected ')' after expression")?;
                Ok(expr)
            }
            _ => Err(self.error("expected expression")),
        }
    }
}
