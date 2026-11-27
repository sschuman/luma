use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{AbiParam, InstBuilder, Type as IrType, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::ast::{BinaryOp, Expr, Parameter, Statement, Type, UnaryOp, Value as AstValue};

const PRINT_SYMBOL: &str = "luma_print_number";
const ENTRY_SYMBOL: &str = "__luma_entry";

#[derive(Clone)]
struct FunctionSignature {
    params: Vec<IrType>,
    result: IrType,
}

struct NativeProgram {
    function_ids: HashMap<String, FuncId>,
    signatures: HashMap<String, FunctionSignature>,
    print_id: FuncId,
}

#[derive(Clone, Copy)]
struct Local {
    variable: Variable,
    ty: IrType,
}

#[derive(Clone, Copy)]
struct NativeValue {
    value: cranelift_codegen::ir::Value,
    ty: IrType,
}

pub fn run(statements: &[Statement]) -> Result<(), String> {
    let (module, entry_id) = compile_jit(statements)?;
    let entry = module.get_finalized_function(entry_id);
    // The JIT entry has the zero-argument, zero-result signature used above.
    let entry: unsafe extern "C" fn() = unsafe { std::mem::transmute(entry) };
    unsafe { entry() };
    Ok(())
}

pub fn benchmark(
    statements: &[Statement],
    iterations: usize,
) -> Result<(Duration, Duration), String> {
    let compile_started = Instant::now();
    let (module, entry_id) = compile_jit(statements)?;
    let compile_time = compile_started.elapsed();
    let entry = module.get_finalized_function(entry_id);
    let entry: unsafe extern "C" fn() = unsafe { std::mem::transmute(entry) };

    let execution_started = Instant::now();
    for _ in 0..iterations {
        unsafe { entry() };
    }
    Ok((compile_time, execution_started.elapsed()))
}

fn compile_jit(statements: &[Statement]) -> Result<(JITModule, FuncId), String> {
    let mut builder = JITBuilder::with_flags(&[("opt_level", "speed")], default_libcall_names())
        .map_err(|error| format!("could not initialize native backend: {error}"))?;
    builder.symbol(PRINT_SYMBOL, native_print_number as *const u8);
    let mut module = JITModule::new(builder);
    let entry_signature = module.make_signature();
    let (_, entry_id) = define_program(
        &mut module,
        ENTRY_SYMBOL,
        Linkage::Local,
        entry_signature,
        false,
        statements,
    )?;

    module
        .finalize_definitions()
        .map_err(|error| format!("native code generation failed: {error}"))?;
    Ok((module, entry_id))
}

pub fn build(statements: &[Statement], output: &Path) -> Result<(), String> {
    let mut flags = settings::builder();
    flags
        .set("opt_level", "speed")
        .map_err(|error| format!("could not configure native optimizer: {error}"))?;
    flags
        .set("is_pic", "true")
        .map_err(|error| format!("could not configure position-independent code: {error}"))?;
    let isa_builder =
        cranelift_native::builder().map_err(|error| format!("unsupported host target: {error}"))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flags))
        .map_err(|error| format!("could not configure native target: {error}"))?;
    let object_builder = ObjectBuilder::new(isa, "luma", default_libcall_names())
        .map_err(|error| format!("could not initialize object backend: {error}"))?;
    let mut module = ObjectModule::new(object_builder);
    let mut entry_signature = module.make_signature();
    entry_signature.returns.push(AbiParam::new(types::I32));
    define_program(
        &mut module,
        "main",
        Linkage::Export,
        entry_signature,
        true,
        statements,
    )?;
    let object = module
        .finish()
        .emit()
        .map_err(|error| format!("could not emit native object: {error}"))?;
    link_object(&object, output)
}

fn define_program<M: Module>(
    module: &mut M,
    entry_name: &str,
    entry_linkage: Linkage,
    entry_signature: cranelift_codegen::ir::Signature,
    entry_returns_i32: bool,
    statements: &[Statement],
) -> Result<(NativeProgram, FuncId), String> {
    let mut function_ids = HashMap::new();
    let mut signatures = HashMap::new();
    for statement in statements {
        if let Statement::Function(name, params, return_type, _) = statement.kind() {
            let signature = function_signature(params, return_type.as_ref())?;
            let mut cranelift_signature = module.make_signature();
            cranelift_signature
                .params
                .extend(signature.params.iter().map(|ty| AbiParam::new(*ty)));
            cranelift_signature
                .returns
                .push(AbiParam::new(signature.result));
            let function_id = module
                .declare_function(
                    &format!("__luma_fn_{name}"),
                    Linkage::Local,
                    &cranelift_signature,
                )
                .map_err(|error| format!("could not declare function '{name}': {error}"))?;
            function_ids.insert(name.clone(), function_id);
            signatures.insert(name.clone(), signature);
        }
    }

    let mut print_signature = module.make_signature();
    print_signature.params.push(AbiParam::new(types::F64));
    let print_id = module
        .declare_function(PRINT_SYMBOL, Linkage::Import, &print_signature)
        .map_err(|error| format!("could not declare native print function: {error}"))?;
    let program = NativeProgram {
        function_ids,
        signatures,
        print_id,
    };

    for statement in statements {
        if let Statement::Function(name, params, _, body) = statement.kind() {
            define_function(
                module,
                program.function_ids[name],
                program.signatures[name].clone(),
                params,
                body,
                &program,
            )?;
        }
    }

    let entry_id = module
        .declare_function(entry_name, entry_linkage, &entry_signature)
        .map_err(|error| format!("could not declare native entry point: {error}"))?;
    define_entry(module, entry_id, statements, &program, entry_returns_i32)?;
    Ok((program, entry_id))
}

fn function_signature(
    params: &[Parameter],
    return_type: Option<&Type>,
) -> Result<FunctionSignature, String> {
    let params = params
        .iter()
        .map(|parameter| {
            parameter
                .annotation
                .as_ref()
                .ok_or_else(|| {
                    format!(
                        "native compilation requires a type annotation for parameter '{}'",
                        parameter.name
                    )
                })
                .and_then(native_type)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let result = return_type
        .ok_or_else(|| "native compilation requires an explicit function return type".to_string())
        .and_then(native_type)?;
    Ok(FunctionSignature { params, result })
}

fn native_type(ty: &Type) -> Result<IrType, String> {
    match ty {
        Type::Number => Ok(types::F64),
        Type::Boolean => Ok(types::I8),
        _ => Err(format!(
            "native backend currently supports only number and bool values, not {ty}"
        )),
    }
}

fn define_function<M: Module>(
    module: &mut M,
    function_id: FuncId,
    signature: FunctionSignature,
    params: &[Parameter],
    body: &[Statement],
    program: &NativeProgram,
) -> Result<(), String> {
    let mut context = module.make_context();
    let frontend_config = module.target_config();
    context.func.signature = module.make_signature();
    context
        .func
        .signature
        .params
        .extend(signature.params.iter().map(|ty| AbiParam::new(*ty)));
    context
        .func
        .signature
        .returns
        .push(AbiParam::new(signature.result));
    let mut builder_context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.seal_block(entry);

    let mut compiler = FunctionCompiler {
        builder,
        module,
        program,
        locals: HashMap::new(),
        terminated: false,
        expected_result: Some(signature.result),
    };

    for (index, parameter) in params.iter().enumerate() {
        let variable = compiler.declare_local(&parameter.name, signature.params[index])?;
        let value = compiler.builder.block_params(entry)[index];
        compiler.builder.def_var(variable, value);
    }
    compiler.compile_statements(body)?;
    if !compiler.terminated {
        return Err("native function can reach its end without returning".to_string());
    }
    compiler.builder.seal_all_blocks();
    let FunctionCompiler { builder, .. } = compiler;
    builder.finalize(frontend_config);
    module
        .define_function(function_id, &mut context)
        .map_err(|error| format!("could not generate native function: {error}"))?;
    module.clear_context(&mut context);
    Ok(())
}

fn define_entry<M: Module>(
    module: &mut M,
    entry_id: FuncId,
    statements: &[Statement],
    program: &NativeProgram,
    entry_returns_i32: bool,
) -> Result<(), String> {
    let mut context = module.make_context();
    let frontend_config = module.target_config();
    context.func.signature = module.make_signature();
    if entry_returns_i32 {
        context
            .func
            .signature
            .returns
            .push(AbiParam::new(types::I32));
    }
    let mut builder_context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
    let entry = builder.create_block();
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let mut compiler = FunctionCompiler {
        builder,
        module,
        program,
        locals: HashMap::new(),
        terminated: false,
        expected_result: None,
    };
    let executable_statements: Vec<_> = statements
        .iter()
        .filter(|statement| !matches!(statement.kind(), Statement::Function(_, _, _, _)))
        .cloned()
        .collect();
    compiler.compile_statements(&executable_statements)?;
    if !compiler.terminated {
        if entry_returns_i32 {
            let result = compiler.builder.ins().iconst(types::I32, 0);
            compiler.builder.ins().return_(&[result]);
        } else {
            compiler.builder.ins().return_(&[]);
        }
    }
    compiler.builder.seal_all_blocks();
    let FunctionCompiler { builder, .. } = compiler;
    builder.finalize(frontend_config);
    module
        .define_function(entry_id, &mut context)
        .map_err(|error| format!("could not generate native entry point: {error}"))?;
    module.clear_context(&mut context);
    Ok(())
}

struct FunctionCompiler<'a, 'm, M: Module> {
    builder: FunctionBuilder<'a>,
    module: &'m mut M,
    program: &'m NativeProgram,
    locals: HashMap<String, Local>,
    terminated: bool,
    expected_result: Option<IrType>,
}

impl<M: Module> FunctionCompiler<'_, '_, M> {
    fn compile_statements(&mut self, statements: &[Statement]) -> Result<(), String> {
        for statement in statements {
            if self.terminated {
                break;
            }
            self.compile_statement(statement)?;
        }
        Ok(())
    }

    fn compile_statement(&mut self, statement: &Statement) -> Result<(), String> {
        match statement {
            Statement::Located(_, statement) => return self.compile_statement(statement),
            Statement::Import(_) | Statement::FromImport(_, _) => {
                return Err("imports are not supported by the native backend".to_string());
            }
            Statement::Let(name, _, expression) => {
                let value = self.compile_expression(expression)?;
                let variable = self.declare_local(name, value.ty)?;
                self.builder.def_var(variable, value.value);
            }
            Statement::Expression(expression) => {
                self.compile_expression(expression)?;
            }
            Statement::Print(expression) => {
                let value = self.compile_expression(expression)?;
                if value.ty != types::F64 {
                    return Err("native print currently accepts only numbers".to_string());
                }
                let print_ref = self
                    .module
                    .declare_func_in_func(self.program.print_id, self.builder.func);
                self.builder.ins().call(print_ref, &[value.value]);
            }
            Statement::Block(statements) => self.compile_statements(statements)?,
            Statement::If(condition, then_branch, else_branch) => {
                self.compile_if(condition, then_branch, else_branch.as_deref())?;
            }
            Statement::While(condition, body) => self.compile_while(condition, body)?,
            Statement::Function(_, _, _, _) => {
                return Err("nested functions are not supported by the native backend".to_string());
            }
            Statement::Return(expression) => {
                let value = self.compile_expression(expression)?;
                if Some(value.ty) != self.expected_result {
                    return Err("return value does not match native function signature".to_string());
                }
                self.builder.ins().return_(&[value.value]);
                self.terminated = true;
            }
        }
        Ok(())
    }

    fn compile_if(
        &mut self,
        condition: &Expr,
        then_branch: &Statement,
        else_branch: Option<&Statement>,
    ) -> Result<(), String> {
        if let Some(else_branch) = else_branch
            && statement_always_returns(then_branch)
            && statement_always_returns(else_branch)
        {
            return Err(
                "native backend does not yet support if/else branches that both return".to_string(),
            );
        }

        let condition = self.compile_expression(condition)?;
        if condition.ty != types::I8 {
            return Err("native if condition must be bool".to_string());
        }
        let then_block = self.builder.create_block();
        let continuation = self.builder.create_block();

        if let Some(else_branch) = else_branch {
            let else_block = self.builder.create_block();
            self.builder
                .ins()
                .brif(condition.value, then_block, &[], else_block, &[]);

            self.builder.switch_to_block(then_block);
            self.terminated = false;
            self.compile_statement(then_branch)?;
            let then_returns = self.terminated;
            if !then_returns {
                self.builder.ins().jump(continuation, &[]);
            }

            self.builder.switch_to_block(else_block);
            self.terminated = false;
            self.compile_statement(else_branch)?;
            let else_returns = self.terminated;
            if !else_returns {
                self.builder.ins().jump(continuation, &[]);
            }
            self.builder.switch_to_block(continuation);
            self.terminated = then_returns && else_returns;
        } else {
            self.builder
                .ins()
                .brif(condition.value, then_block, &[], continuation, &[]);
            self.builder.switch_to_block(then_block);
            self.terminated = false;
            self.compile_statement(then_branch)?;
            if !self.terminated {
                self.builder.ins().jump(continuation, &[]);
            }
            self.builder.switch_to_block(continuation);
            self.terminated = false;
        }
        Ok(())
    }

    fn compile_while(&mut self, condition: &Expr, body: &Statement) -> Result<(), String> {
        let header = self.builder.create_block();
        let loop_body = self.builder.create_block();
        let exit = self.builder.create_block();
        self.builder.ins().jump(header, &[]);

        self.builder.switch_to_block(header);
        self.terminated = false;
        let condition = self.compile_expression(condition)?;
        if condition.ty != types::I8 {
            return Err("native while condition must be bool".to_string());
        }
        self.builder
            .ins()
            .brif(condition.value, loop_body, &[], exit, &[]);

        self.builder.switch_to_block(loop_body);
        self.terminated = false;
        self.compile_statement(body)?;
        if !self.terminated {
            self.builder.ins().jump(header, &[]);
        }

        self.builder.switch_to_block(exit);
        self.terminated = false;
        Ok(())
    }

    fn compile_expression(&mut self, expression: &Expr) -> Result<NativeValue, String> {
        match expression {
            Expr::Literal(AstValue::Number(number)) => Ok(NativeValue {
                value: self.builder.ins().f64const(*number),
                ty: types::F64,
            }),
            Expr::Literal(AstValue::Boolean(boolean)) => Ok(NativeValue {
                value: self.builder.ins().iconst(types::I8, i64::from(*boolean)),
                ty: types::I8,
            }),
            Expr::Literal(AstValue::String(_)) | Expr::Literal(AstValue::Unit) => {
                Err("native backend currently supports only number and bool values".to_string())
            }
            Expr::Identifier(name) => {
                let local = self
                    .locals
                    .get(name)
                    .ok_or_else(|| format!("native backend cannot access '{name}' here"))?;
                Ok(NativeValue {
                    value: self.builder.use_var(local.variable),
                    ty: local.ty,
                })
            }
            Expr::Assign(name, expression) => {
                let value = self.compile_expression(expression)?;
                let variable = self.declare_local(name, value.ty)?;
                self.builder.def_var(variable, value.value);
                Ok(value)
            }
            Expr::Unary(operator, expression) => {
                let operand = self.compile_expression(expression)?;
                match operator {
                    UnaryOp::Minus if operand.ty == types::F64 => Ok(NativeValue {
                        value: self.builder.ins().fneg(operand.value),
                        ty: types::F64,
                    }),
                    UnaryOp::Not if operand.ty == types::I8 => Ok(NativeValue {
                        value: self
                            .builder
                            .ins()
                            .icmp_imm_u(IntCC::Equal, operand.value, 0),
                        ty: types::I8,
                    }),
                    _ => Err("unsupported operand type in native unary expression".to_string()),
                }
            }
            Expr::Binary(left, operator, right) => {
                let left = self.compile_expression(left)?;
                let right = self.compile_expression(right)?;
                self.compile_binary(*operator, left, right)
            }
            Expr::Call(callee, arguments) => {
                let Expr::Identifier(name) = callee.as_ref() else {
                    return Err("native backend supports only direct function calls".to_string());
                };
                let function_id = *self
                    .program
                    .function_ids
                    .get(name)
                    .ok_or_else(|| format!("native backend cannot call function '{name}'"))?;
                let signature = self.program.signatures[name].clone();
                if arguments.len() != signature.params.len() {
                    return Err(format!(
                        "function '{name}' expects {} arguments, got {}",
                        signature.params.len(),
                        arguments.len()
                    ));
                }
                let values = arguments
                    .iter()
                    .map(|argument| self.compile_expression(argument))
                    .collect::<Result<Vec<_>, _>>()?;
                for (value, expected) in values.iter().zip(&signature.params) {
                    if value.ty != *expected {
                        return Err(format!(
                            "argument to '{name}' has native type {}, expected {}",
                            value.ty, expected
                        ));
                    }
                }
                let arguments: Vec<_> = values.iter().map(|value| value.value).collect();
                let function_ref = self
                    .module
                    .declare_func_in_func(function_id, self.builder.func);
                let call = self.builder.ins().call(function_ref, &arguments);
                let value = self.builder.func.dfg.inst_results(call)[0];
                Ok(NativeValue {
                    value,
                    ty: signature.result,
                })
            }
            Expr::Member(_, _) => {
                Err("module members are not supported by the native backend".to_string())
            }
        }
    }

    fn compile_binary(
        &mut self,
        operator: BinaryOp,
        left: NativeValue,
        right: NativeValue,
    ) -> Result<NativeValue, String> {
        let value = match operator {
            BinaryOp::Add if left.ty == types::F64 && right.ty == types::F64 => {
                self.builder.ins().fadd(left.value, right.value)
            }
            BinaryOp::Subtract if left.ty == types::F64 && right.ty == types::F64 => {
                self.builder.ins().fsub(left.value, right.value)
            }
            BinaryOp::Multiply if left.ty == types::F64 && right.ty == types::F64 => {
                self.builder.ins().fmul(left.value, right.value)
            }
            BinaryOp::Divide if left.ty == types::F64 && right.ty == types::F64 => {
                self.builder.ins().fdiv(left.value, right.value)
            }
            BinaryOp::Equal | BinaryOp::NotEqual
                if left.ty == types::F64 && right.ty == types::F64 =>
            {
                let condition = if operator == BinaryOp::Equal {
                    FloatCC::Equal
                } else {
                    FloatCC::NotEqual
                };
                self.builder.ins().fcmp(condition, left.value, right.value)
            }
            BinaryOp::Equal | BinaryOp::NotEqual
                if left.ty == types::I8 && right.ty == types::I8 =>
            {
                let condition = if operator == BinaryOp::Equal {
                    IntCC::Equal
                } else {
                    IntCC::NotEqual
                };
                self.builder.ins().icmp(condition, left.value, right.value)
            }
            BinaryOp::Less if left.ty == types::F64 && right.ty == types::F64 => self
                .builder
                .ins()
                .fcmp(FloatCC::LessThan, left.value, right.value),
            BinaryOp::LessEqual if left.ty == types::F64 && right.ty == types::F64 => self
                .builder
                .ins()
                .fcmp(FloatCC::LessThanOrEqual, left.value, right.value),
            BinaryOp::Greater if left.ty == types::F64 && right.ty == types::F64 => self
                .builder
                .ins()
                .fcmp(FloatCC::GreaterThan, left.value, right.value),
            BinaryOp::GreaterEqual if left.ty == types::F64 && right.ty == types::F64 => self
                .builder
                .ins()
                .fcmp(FloatCC::GreaterThanOrEqual, left.value, right.value),
            _ => return Err("unsupported operand types in native binary expression".to_string()),
        };
        let ty = match operator {
            BinaryOp::Add | BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide => {
                types::F64
            }
            _ => types::I8,
        };
        Ok(NativeValue { value, ty })
    }

    fn declare_local(&mut self, name: &str, ty: IrType) -> Result<Variable, String> {
        if let Some(local) = self.locals.get(name) {
            if local.ty != ty {
                return Err(format!(
                    "native variable '{name}' changes from {} to {}",
                    local.ty, ty
                ));
            }
            return Ok(local.variable);
        }
        let variable = self.builder.declare_var(ty);
        self.locals.insert(name.to_string(), Local { variable, ty });
        Ok(variable)
    }
}

fn statement_always_returns(statement: &Statement) -> bool {
    match statement.kind() {
        Statement::Located(_, statement) => statement_always_returns(statement),
        Statement::Return(_) => true,
        Statement::Block(statements) => statements.iter().any(statement_always_returns),
        Statement::If(_, then_branch, Some(else_branch)) => {
            statement_always_returns(then_branch) && statement_always_returns(else_branch)
        }
        _ => false,
    }
}

extern "C" fn native_print_number(value: f64) {
    if value.fract() == 0.0 {
        let _ = writeln!(std::io::stdout().lock(), "{value:.0}");
    } else {
        let _ = writeln!(std::io::stdout().lock(), "{value}");
    }
}

const C_RUNTIME: &str = r#"
#include <stdio.h>
void luma_print_number(double value) {
    printf("%.15g\n", value);
}
"#;

struct TemporaryObject(PathBuf);

impl Drop for TemporaryObject {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn link_object(object: &[u8], output: &Path) -> Result<(), String> {
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
    let mut temporary = None;
    for _ in 0..16 {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("luma-{}-{id}.o", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let temp = TemporaryObject(path);
                file.write_all(object)
                    .map_err(|error| format!("could not write native object: {error}"))?;
                temporary = Some(temp);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!("could not create temporary object file: {error}"));
            }
        }
    }
    let temporary =
        temporary.ok_or_else(|| "could not allocate a temporary object filename".to_string())?;

    let mut linker = Command::new("cc")
        .arg(&temporary.0)
        .arg("-x")
        .arg("c")
        .arg("-")
        .arg("-o")
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start system linker 'cc': {error}"))?;
    let write_result = linker
        .stdin
        .as_mut()
        .ok_or_else(|| "system linker stdin was unavailable".to_string())?
        .write_all(C_RUNTIME.as_bytes());
    drop(linker.stdin.take());
    if let Err(error) = write_result {
        let _ = linker.kill();
        return Err(format!("could not pass runtime shim to linker: {error}"));
    }
    let result = linker
        .wait_with_output()
        .map_err(|error| format!("could not wait for system linker: {error}"))?;
    if !result.status.success() {
        return Err(format!(
            "native linking failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(())
}
