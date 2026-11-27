use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::ast::{BinaryOp, Expr, SourceLocation, Statement, UnaryOp, Value as AstValue};

type Env = Rc<RefCell<Environment>>;

#[derive(Clone, Debug)]
pub enum Value {
    Number(f64),
    Boolean(bool),
    String(String),
    Unit,
    Function(Rc<Closure>),
    Module(String),
    BuiltinFunction(BuiltinFunction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinFunction {
    Abs,
    Sqrt,
    Floor,
    Ceil,
    TextLen,
    Upper,
    Lower,
}

impl Value {
    fn truthy(&self) -> bool {
        match self {
            Value::Boolean(value) => *value,
            Value::Unit => false,
            _ => true,
        }
    }

    fn equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::Boolean(a), Value::Boolean(b)) => a == b,
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Unit, Value::Unit) => true,
            (Value::Function(a), Value::Function(b)) => Rc::ptr_eq(a, b),
            (Value::Module(a), Value::Module(b)) => a == b,
            (Value::BuiltinFunction(a), Value::BuiltinFunction(b)) => a == b,
            _ => false,
        }
    }

    fn display(&self) -> String {
        match self {
            Value::Number(value) if value.fract() == 0.0 => format!("{value:.0}"),
            Value::Number(value) => value.to_string(),
            Value::Boolean(value) => value.to_string(),
            Value::String(value) => value.clone(),
            Value::Unit => "unit".to_string(),
            Value::Function(_) | Value::BuiltinFunction(_) => "<function>".to_string(),
            Value::Module(name) => format!("<module {name}>"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FunctionCode {
    name: String,
    params: Vec<String>,
    instructions: Vec<Instruction>,
}

#[derive(Clone, Debug)]
pub struct Closure {
    code: Rc<FunctionCode>,
    environment: Env,
}

#[derive(Clone, Debug)]
enum Instruction {
    Constant(Value),
    Get(String),
    Declare(String),
    Set(String),
    Duplicate,
    Pop,
    Negate,
    Not,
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
    Print,
    SetLocation(SourceLocation),
    LoadModule(String),
    GetMember(String),
    Jump(usize),
    JumpIfFalse(usize),
    Closure(Rc<FunctionCode>),
    Call(usize),
    Return,
    Halt,
}

#[derive(Clone, Debug)]
pub struct Chunk {
    code: Rc<FunctionCode>,
}

pub fn compile(statements: &[Statement]) -> Chunk {
    let mut compiler = Compiler::new("<main>".to_string(), Vec::new());
    compiler.compile_statements(statements);
    compiler.emit(Instruction::Halt);
    Chunk {
        code: Rc::new(FunctionCode {
            name: compiler.name,
            params: compiler.params,
            instructions: compiler.instructions,
        }),
    }
}

struct Compiler {
    name: String,
    params: Vec<String>,
    instructions: Vec<Instruction>,
}

impl Compiler {
    fn new(name: String, params: Vec<String>) -> Self {
        Self {
            name,
            params,
            instructions: Vec::new(),
        }
    }

    fn emit(&mut self, instruction: Instruction) -> usize {
        let index = self.instructions.len();
        self.instructions.push(instruction);
        index
    }

    fn patch_jump(&mut self, index: usize) {
        let destination = self.instructions.len();
        match &mut self.instructions[index] {
            Instruction::Jump(target) | Instruction::JumpIfFalse(target) => {
                *target = destination;
            }
            _ => unreachable!("patch target must be a jump"),
        }
    }

    fn compile_statements(&mut self, statements: &[Statement]) {
        for statement in statements {
            let (location, statement) = match statement {
                Statement::Located(location, statement) => (Some(location), statement.kind()),
                statement => (None, statement.kind()),
            };
            if let Statement::Function(name, parameters, _, body) = statement {
                if let Some(location) = location {
                    self.emit(Instruction::SetLocation(location.clone()));
                }
                self.compile_function(name, parameters, body);
            }
        }

        for statement in statements {
            if !matches!(statement.kind(), Statement::Function(..)) {
                self.compile_statement(statement);
            }
        }
    }

    fn compile_function(
        &mut self,
        name: &str,
        parameters: &[crate::ast::Parameter],
        body: &[Statement],
    ) {
        let mut function = Compiler::new(
            name.to_string(),
            parameters
                .iter()
                .map(|parameter| parameter.name.clone())
                .collect(),
        );
        function.compile_statements(body);
        function.emit(Instruction::Constant(Value::Unit));
        function.emit(Instruction::Return);
        self.emit(Instruction::Closure(Rc::new(FunctionCode {
            name: function.name,
            params: function.params,
            instructions: function.instructions,
        })));
        self.emit(Instruction::Declare(name.to_string()));
    }

    fn compile_statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Located(location, statement) => {
                self.emit(Instruction::SetLocation(location.clone()));
                self.compile_statement(statement);
            }
            Statement::Import(module) => {
                self.emit(Instruction::LoadModule(module.clone()));
                self.emit(Instruction::Declare(module.clone()));
            }
            Statement::FromImport(module, names) => {
                for name in names {
                    self.emit(Instruction::LoadModule(module.clone()));
                    self.emit(Instruction::GetMember(name.clone()));
                    self.emit(Instruction::Declare(name.clone()));
                }
            }
            Statement::Let(name, _, initializer) => {
                self.compile_expression(initializer);
                self.emit(Instruction::Declare(name.clone()));
            }
            Statement::Expression(expression) => {
                self.compile_expression(expression);
                self.emit(Instruction::Pop);
            }
            Statement::Print(expression) => {
                self.compile_expression(expression);
                self.emit(Instruction::Print);
            }
            Statement::Block(statements) => {
                self.compile_statements(statements);
            }
            Statement::If(condition, then_branch, else_branch) => {
                self.compile_expression(condition);
                let false_jump = self.emit(Instruction::JumpIfFalse(usize::MAX));
                self.compile_statement(then_branch);
                if let Some(else_branch) = else_branch {
                    let end_jump = self.emit(Instruction::Jump(usize::MAX));
                    self.patch_jump(false_jump);
                    self.compile_statement(else_branch);
                    self.patch_jump(end_jump);
                } else {
                    self.patch_jump(false_jump);
                }
            }
            Statement::While(condition, body) => {
                let loop_start = self.instructions.len();
                self.compile_expression(condition);
                let exit_jump = self.emit(Instruction::JumpIfFalse(usize::MAX));
                self.compile_statement(body);
                self.emit(Instruction::Jump(loop_start));
                self.patch_jump(exit_jump);
            }
            Statement::Function(name, params, _, body) => {
                self.compile_function(name, params, body);
            }
            Statement::Return(expression) => {
                self.compile_expression(expression);
                self.emit(Instruction::Return);
            }
        }
    }

    fn compile_expression(&mut self, expression: &Expr) {
        match expression {
            Expr::Literal(AstValue::Number(value)) => {
                self.emit(Instruction::Constant(Value::Number(*value)));
            }
            Expr::Literal(AstValue::Boolean(value)) => {
                self.emit(Instruction::Constant(Value::Boolean(*value)));
            }
            Expr::Literal(AstValue::String(value)) => {
                self.emit(Instruction::Constant(Value::String(value.clone())));
            }
            Expr::Literal(AstValue::Unit) => {
                self.emit(Instruction::Constant(Value::Unit));
            }
            Expr::Identifier(name) => {
                self.emit(Instruction::Get(name.clone()));
            }
            Expr::Assign(name, value) => {
                self.compile_expression(value);
                self.emit(Instruction::Duplicate);
                self.emit(Instruction::Set(name.clone()));
            }
            Expr::Unary(operator, expression) => {
                self.compile_expression(expression);
                self.emit(match operator {
                    UnaryOp::Minus => Instruction::Negate,
                    UnaryOp::Not => Instruction::Not,
                });
            }
            Expr::Binary(left, operator, right) => {
                self.compile_expression(left);
                self.compile_expression(right);
                self.emit(match operator {
                    BinaryOp::Add => Instruction::Add,
                    BinaryOp::Subtract => Instruction::Subtract,
                    BinaryOp::Multiply => Instruction::Multiply,
                    BinaryOp::Divide => Instruction::Divide,
                    BinaryOp::Equal => Instruction::Equal,
                    BinaryOp::NotEqual => Instruction::NotEqual,
                    BinaryOp::Less => Instruction::Less,
                    BinaryOp::LessEqual => Instruction::LessEqual,
                    BinaryOp::Greater => Instruction::Greater,
                    BinaryOp::GreaterEqual => Instruction::GreaterEqual,
                });
            }
            Expr::Call(callee, arguments) => {
                self.compile_expression(callee);
                for argument in arguments {
                    self.compile_expression(argument);
                }
                self.emit(Instruction::Call(arguments.len()));
            }
            Expr::Member(object, name) => {
                self.compile_expression(object);
                self.emit(Instruction::GetMember(name.clone()));
            }
        }
    }
}

#[derive(Debug)]
struct Environment {
    values: BTreeMap<String, Value>,
    parent: Option<Env>,
}

impl Environment {
    fn root() -> Env {
        Rc::new(RefCell::new(Self {
            values: BTreeMap::new(),
            parent: None,
        }))
    }

    fn child(parent: &Env) -> Env {
        Rc::new(RefCell::new(Self {
            values: BTreeMap::new(),
            parent: Some(Rc::clone(parent)),
        }))
    }

    fn get(environment: &Env, name: &str) -> Result<Value, String> {
        let current = environment.borrow();
        if let Some(value) = current.values.get(name) {
            return Ok(value.clone());
        }
        if let Some(parent) = &current.parent {
            return Self::get(parent, name);
        }
        Err(format!("undefined name '{name}'"))
    }

    fn set(environment: &Env, name: &str, value: Value) -> Result<(), String> {
        let mut current = environment.borrow_mut();
        if current.values.contains_key(name) {
            current.values.insert(name.to_string(), value);
            return Ok(());
        }
        let parent = current.parent.clone();
        drop(current);
        if let Some(parent) = parent.filter(|parent| Self::contains(parent, name)) {
            Self::set(&parent, name, value)
        } else {
            Self::declare(environment, name, value);
            Ok(())
        }
    }

    fn contains(environment: &Env, name: &str) -> bool {
        let current = environment.borrow();
        current.values.contains_key(name)
            || current
                .parent
                .as_ref()
                .is_some_and(|parent| Self::contains(parent, name))
    }

    fn declare(environment: &Env, name: &str, value: Value) {
        environment
            .borrow_mut()
            .values
            .insert(name.to_string(), value);
    }
}

pub struct Vm {
    global: Env,
    current_location: Option<SourceLocation>,
}

impl Vm {
    pub fn new() -> Self {
        Self {
            global: Environment::root(),
            current_location: None,
        }
    }

    pub fn execute(&mut self, chunk: &Chunk) -> Result<(), String> {
        self.current_location = None;
        self.run(Rc::clone(&chunk.code), Rc::clone(&self.global), true)
            .map(|_| ())
            .map_err(|error| match &self.current_location {
                Some(location) => location.format_error(&error),
                None => error,
            })
    }

    #[cfg(test)]
    pub fn get_global(&self, name: &str) -> Result<Value, String> {
        Environment::get(&self.global, name)
    }

    fn run(
        &mut self,
        code: Rc<FunctionCode>,
        environment: Env,
        main: bool,
    ) -> Result<Value, String> {
        let mut stack = Vec::new();
        let mut ip = 0;

        while let Some(instruction) = code.instructions.get(ip).cloned() {
            ip += 1;
            match instruction {
                Instruction::Constant(value) => stack.push(value),
                Instruction::Get(name) => stack.push(Environment::get(&environment, &name)?),
                Instruction::Declare(name) => {
                    let value = pop(&mut stack)?;
                    Environment::declare(&environment, &name, value);
                }
                Instruction::Set(name) => {
                    let value = pop(&mut stack)?;
                    Environment::set(&environment, &name, value)?;
                }
                Instruction::Duplicate => {
                    let value = stack
                        .last()
                        .cloned()
                        .ok_or_else(|| "bytecode stack underflow".to_string())?;
                    stack.push(value);
                }
                Instruction::Pop => {
                    pop(&mut stack)?;
                }
                Instruction::Negate => match pop(&mut stack)? {
                    Value::Number(value) => stack.push(Value::Number(-value)),
                    _ => return Err("operand must be a number".to_string()),
                },
                Instruction::Not => {
                    let value = pop(&mut stack)?;
                    stack.push(Value::Boolean(!value.truthy()));
                }
                Instruction::Add => {
                    let (left, right) = pop_pair(&mut stack)?;
                    match (left, right) {
                        (Value::Number(a), Value::Number(b)) => {
                            stack.push(Value::Number(a + b));
                        }
                        (Value::String(a), Value::String(b)) => {
                            stack.push(Value::String(format!("{a}{b}")));
                        }
                        _ => {
                            return Err(
                                "operator '+' requires two numbers or two strings".to_string()
                            );
                        }
                    }
                }
                Instruction::Subtract => numeric(&mut stack, |a, b| a - b)?,
                Instruction::Multiply => numeric(&mut stack, |a, b| a * b)?,
                Instruction::Divide => numeric(&mut stack, |a, b| a / b)?,
                Instruction::Equal => compare_equality(&mut stack, false)?,
                Instruction::NotEqual => compare_equality(&mut stack, true)?,
                Instruction::Less => compare_numbers(&mut stack, |a, b| a < b)?,
                Instruction::LessEqual => compare_numbers(&mut stack, |a, b| a <= b)?,
                Instruction::Greater => compare_numbers(&mut stack, |a, b| a > b)?,
                Instruction::GreaterEqual => compare_numbers(&mut stack, |a, b| a >= b)?,
                Instruction::Print => println!("{}", pop(&mut stack)?.display()),
                Instruction::SetLocation(location) => self.current_location = Some(location),
                Instruction::LoadModule(name) => stack.push(Value::Module(name)),
                Instruction::GetMember(name) => {
                    let module = pop(&mut stack)?;
                    stack.push(module_member(module, &name)?);
                }
                Instruction::Jump(target) => ip = target,
                Instruction::JumpIfFalse(target) => {
                    if !pop(&mut stack)?.truthy() {
                        ip = target;
                    }
                }
                Instruction::Closure(function) => {
                    stack.push(Value::Function(Rc::new(Closure {
                        code: function,
                        environment: Rc::clone(&environment),
                    })));
                }
                Instruction::Call(argument_count) => {
                    if stack.len() < argument_count + 1 {
                        return Err("bytecode stack underflow".to_string());
                    }
                    let args_start = stack.len() - argument_count;
                    let arguments = stack.split_off(args_start);
                    let callee = pop(&mut stack)?;
                    match callee {
                        Value::Function(function) => {
                            stack.push(self.call(function, arguments)?);
                        }
                        Value::BuiltinFunction(function) => {
                            stack.push(call_builtin(function, arguments)?);
                        }
                        _ => return Err("attempted to call a non-function".to_string()),
                    }
                }
                Instruction::Return => {
                    let value = pop(&mut stack)?;
                    if main {
                        return Err(format!("unexpected return of {}", value.display()));
                    }
                    return Ok(value);
                }
                Instruction::Halt => return Ok(Value::Unit),
            }
        }
        Ok(Value::Unit)
    }

    fn call(&mut self, function: Rc<Closure>, arguments: Vec<Value>) -> Result<Value, String> {
        if arguments.len() != function.code.params.len() {
            return Err(format!(
                "function '{}' expected {} arguments, got {}",
                function.code.name,
                function.code.params.len(),
                arguments.len()
            ));
        }
        let environment = Environment::child(&function.environment);
        for (name, value) in function.code.params.iter().zip(arguments) {
            Environment::declare(&environment, name, value);
        }
        self.run(Rc::clone(&function.code), environment, false)
    }
}

fn module_member(module: Value, name: &str) -> Result<Value, String> {
    let Value::Module(module) = module else {
        return Err("member access requires a module".to_string());
    };
    let function = match (module.as_str(), name) {
        ("math", "abs") => BuiltinFunction::Abs,
        ("math", "sqrt") => BuiltinFunction::Sqrt,
        ("math", "floor") => BuiltinFunction::Floor,
        ("math", "ceil") => BuiltinFunction::Ceil,
        ("text", "len") => BuiltinFunction::TextLen,
        ("text", "upper") => BuiltinFunction::Upper,
        ("text", "lower") => BuiltinFunction::Lower,
        _ => return Err(format!("module '{module}' has no member '{name}'")),
    };
    Ok(Value::BuiltinFunction(function))
}

fn call_builtin(function: BuiltinFunction, arguments: Vec<Value>) -> Result<Value, String> {
    if arguments.len() != 1 {
        return Err(format!(
            "standard-library function expects 1 argument, got {}",
            arguments.len()
        ));
    }
    let Some(argument) = arguments.into_iter().next() else {
        return Err("standard-library function requires 1 argument".to_string());
    };
    match (function, argument) {
        (BuiltinFunction::Abs, Value::Number(value)) => Ok(Value::Number(value.abs())),
        (BuiltinFunction::Sqrt, Value::Number(value)) => Ok(Value::Number(value.sqrt())),
        (BuiltinFunction::Floor, Value::Number(value)) => Ok(Value::Number(value.floor())),
        (BuiltinFunction::Ceil, Value::Number(value)) => Ok(Value::Number(value.ceil())),
        (BuiltinFunction::TextLen, Value::String(value)) => {
            Ok(Value::Number(value.chars().count() as f64))
        }
        (BuiltinFunction::Upper, Value::String(value)) => Ok(Value::String(value.to_uppercase())),
        (BuiltinFunction::Lower, Value::String(value)) => Ok(Value::String(value.to_lowercase())),
        _ => Err("standard-library function received an invalid argument".to_string()),
    }
}

fn pop(stack: &mut Vec<Value>) -> Result<Value, String> {
    stack
        .pop()
        .ok_or_else(|| "bytecode stack underflow".to_string())
}

fn pop_pair(stack: &mut Vec<Value>) -> Result<(Value, Value), String> {
    let right = pop(stack)?;
    let left = pop(stack)?;
    Ok((left, right))
}

fn numeric(stack: &mut Vec<Value>, operation: impl Fn(f64, f64) -> f64) -> Result<(), String> {
    let (left, right) = pop_pair(stack)?;
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            stack.push(Value::Number(operation(a, b)));
            Ok(())
        }
        _ => Err("numeric operator requires two numbers".to_string()),
    }
}

fn compare_equality(stack: &mut Vec<Value>, invert: bool) -> Result<(), String> {
    let (left, right) = pop_pair(stack)?;
    let equal = left.equals(&right);
    stack.push(Value::Boolean(if invert { !equal } else { equal }));
    Ok(())
}

fn compare_numbers(
    stack: &mut Vec<Value>,
    operation: impl Fn(f64, f64) -> bool,
) -> Result<(), String> {
    let (left, right) = pop_pair(stack)?;
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            stack.push(Value::Boolean(operation(a, b)));
            Ok(())
        }
        _ => Err("comparison operator requires two numbers".to_string()),
    }
}
