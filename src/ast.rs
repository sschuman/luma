#[derive(Debug, Clone)]
pub enum Expr {
    Literal(Value),
    Identifier(String),
    Unary(UnaryOp, Box<Expr>),
    Binary(Box<Expr>, BinaryOp, Box<Expr>),
    Assign(String, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Member(Box<Expr>, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Number,
    Boolean,
    String,
    Unit,
    Unknown,
    Module(String),
    Function(Vec<Type>, Box<Type>),
}

#[derive(Debug, Clone)]
pub enum Value {
    Number(f64),
    Boolean(bool),
    String(String),
    Unit,
}

#[derive(Debug, Clone)]
pub struct Parameter {
    pub name: String,
    pub annotation: Option<Type>,
}

#[derive(Debug, Clone, Copy)]
pub enum UnaryOp {
    Minus,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone)]
pub enum Statement {
    Located(SourceLocation, Box<Statement>),
    Import(String),
    FromImport(String, Vec<String>),
    Let(String, Option<Type>, Expr),
    Expression(Expr),
    Print(Expr),
    Block(Vec<Statement>),
    If(Expr, Box<Statement>, Option<Box<Statement>>),
    While(Expr, Box<Statement>),
    Function(String, Vec<Parameter>, Option<Type>, Vec<Statement>),
    Return(Expr),
}

#[derive(Debug, Clone)]
pub struct SourceLocation {
    pub source_path: Option<String>,
    pub line: usize,
    pub column: usize,
}

impl SourceLocation {
    pub fn format_error(&self, error: &str) -> String {
        match &self.source_path {
            Some(path) => format!("{path}:{}:{}: {error}", self.line, self.column),
            None => format!("{}:{}: {error}", self.line, self.column),
        }
    }
}

impl Statement {
    pub fn kind(&self) -> &Statement {
        match self {
            Statement::Located(_, statement) => statement.kind(),
            statement => statement,
        }
    }
}
