mod ast;
mod bytecode;
mod lexer;
mod native;
mod parser;
mod token;
mod typechecker;

use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Instant;

use bytecode::{Vm, compile};
use parser::Parser;

fn run(source: &str) -> Result<(), String> {
    let mut vm = Vm::new();
    let mut checker = typechecker::TypeChecker::new();
    run_in_vm(source, &mut vm, &mut checker)
}

fn run_native(source: &str) -> Result<(), String> {
    let mut parser = Parser::new(source)?;
    let statements = parser.parse()?;
    let mut checker = typechecker::TypeChecker::new();
    checker.check(&statements)?;
    native::run(&statements)
}

fn build_native(source: &str, output: &Path) -> Result<(), String> {
    let mut parser = Parser::new(source)?;
    let statements = parser.parse()?;
    let mut checker = typechecker::TypeChecker::new();
    checker.check(&statements)?;
    native::build(&statements, output)
}

fn benchmark(source: &str, iterations: usize) -> Result<(), String> {
    if iterations == 0 {
        return Err("benchmark iterations must be greater than zero".to_string());
    }

    let mut parser = Parser::new(source)?;
    let statements = parser.parse()?;
    let mut checker = typechecker::TypeChecker::new();
    checker.check(&statements)?;
    if statements.iter().any(contains_print) {
        return Err("benchmark programs must not print".to_string());
    }

    let functions: Vec<_> = statements
        .iter()
        .filter(|statement| matches!(statement, ast::Statement::Function(..)))
        .cloned()
        .collect();
    let executable: Vec<_> = statements
        .iter()
        .filter(|statement| !matches!(statement, ast::Statement::Function(..)))
        .cloned()
        .collect();
    let setup = compile(&functions);
    let program = compile(&executable);
    let mut vm = Vm::new();
    vm.execute(&setup)?;

    let vm_started = Instant::now();
    for _ in 0..iterations {
        vm.execute(&program)?;
    }
    let vm_time = vm_started.elapsed();
    let (native_compile_time, native_execution_time) = native::benchmark(&statements, iterations)?;

    println!("iterations: {iterations}");
    println!(
        "bytecode execution (excluding compile): {:.3} ms",
        vm_time.as_secs_f64() * 1000.0
    );
    println!(
        "native JIT compilation: {:.3} ms",
        native_compile_time.as_secs_f64() * 1000.0
    );
    println!(
        "native execution: {:.3} ms",
        native_execution_time.as_secs_f64() * 1000.0
    );
    if !native_execution_time.is_zero() {
        println!(
            "execution speedup: {:.2}x",
            vm_time.as_secs_f64() / native_execution_time.as_secs_f64()
        );
    }
    Ok(())
}

fn contains_print(statement: &ast::Statement) -> bool {
    match statement {
        ast::Statement::Print(_) => true,
        ast::Statement::Block(statements) => statements.iter().any(contains_print),
        ast::Statement::If(_, then_branch, else_branch) => {
            contains_print(then_branch) || else_branch.as_deref().is_some_and(contains_print)
        }
        ast::Statement::While(_, body) => contains_print(body),
        ast::Statement::Function(_, _, _, body) => body.iter().any(contains_print),
        _ => false,
    }
}

fn run_in_vm(
    source: &str,
    vm: &mut Vm,
    checker: &mut typechecker::TypeChecker,
) -> Result<(), String> {
    let mut parser = Parser::new(source)?;
    let statements = parser.parse()?;
    checker.check(&statements)?;
    let chunk = compile(&statements);
    vm.execute(&chunk)
}

fn repl() -> Result<(), String> {
    let stdin = io::stdin();
    let mut stdin = stdin.lock();
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    let mut vm = Vm::new();
    let mut checker = typechecker::TypeChecker::new();
    let mut block = String::new();

    loop {
        let prompt = if block.is_empty() { "luma> " } else { "... " };
        write!(stdout, "{prompt}").map_err(|error| error.to_string())?;
        stdout.flush().map_err(|error| error.to_string())?;

        let mut line = String::new();
        let bytes_read = stdin
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        if bytes_read == 0 {
            if !block.is_empty()
                && let Err(error) = run_in_vm(&block, &mut vm, &mut checker)
            {
                eprintln!("error: {error}");
            }
            break;
        }

        if block.is_empty() && line.trim() == "exit" {
            break;
        }

        if !block.is_empty() {
            if line.trim().is_empty() {
                if let Err(error) = run_in_vm(&block, &mut vm, &mut checker) {
                    eprintln!("error: {error}");
                }
                block.clear();
            } else {
                block.push_str(&line);
            }
        } else if line.trim_end().ends_with(':') {
            block.push_str(&line);
        } else if let Err(error) = run_in_vm(&line, &mut vm, &mut checker) {
            eprintln!("error: {error}");
        }
    }
    Ok(())
}

fn main() {
    let mut args = env::args().skip(1);
    let Some(first_arg) = args.next() else {
        if let Err(error) = repl() {
            eprintln!("error: {error}");
        }
        return;
    };

    if first_arg == "--build" {
        let Some(input) = args.next() else {
            eprintln!("usage: luma --build <file.luma> <output>");
            std::process::exit(2);
        };
        let Some(output) = args.next() else {
            eprintln!("usage: luma --build <file.luma> <output>");
            std::process::exit(2);
        };
        if args.next().is_some() {
            eprintln!("usage: luma --build <file.luma> <output>");
            std::process::exit(2);
        }
        let result = fs::read_to_string(&input)
            .map_err(|error| format!("could not read '{input}': {error}"))
            .and_then(|source| build_native(&source, Path::new(&output)));
        if let Err(error) = result {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
        println!("built {output}");
        return;
    }

    if first_arg == "--bench" {
        let Some(input) = args.next() else {
            eprintln!("usage: luma --bench <file.luma> [iterations]");
            std::process::exit(2);
        };
        let iterations = match args.next() {
            Some(value) => match value.parse::<usize>() {
                Ok(iterations) if iterations > 0 => iterations,
                _ => {
                    eprintln!("error: iterations must be a positive integer");
                    std::process::exit(2);
                }
            },
            None => 3,
        };
        if args.next().is_some() {
            eprintln!("usage: luma --bench <file.luma> [iterations]");
            std::process::exit(2);
        }
        let result = fs::read_to_string(&input)
            .map_err(|error| format!("could not read '{input}': {error}"))
            .and_then(|source| benchmark(&source, iterations));
        if let Err(error) = result {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
        return;
    }

    let (path, native_mode) = if first_arg == "--native" {
        let Some(path) = args.next() else {
            eprintln!("usage: luma --native <file.luma>");
            std::process::exit(2);
        };
        (path, true)
    } else {
        (first_arg, false)
    };

    match fs::read_to_string(&path) {
        Ok(source) => {
            let result = if native_mode {
                run_native(&source)
            } else {
                run(&source)
            };
            if let Err(error) = result {
                eprintln!("error: {error}");
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("error: could not read '{path}': {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_functions_and_control_flow() {
        let source = r#"def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

result = fib(10)
"#;
        let mut vm = Vm::new();
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let chunk = compile(&statements);
        assert!(vm.execute(&chunk).is_ok());
        assert!(matches!(
            vm.get_global("result"),
            Ok(bytecode::Value::Number(55.0))
        ));
    }

    #[test]
    fn rejects_undefined_names() {
        let source = "print(missing)\n";
        assert!(run(source).is_err());
    }

    #[test]
    fn supports_assignment() {
        let source = "x = 1\nx = x + 2\n";
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let chunk = compile(&statements);
        let mut vm = Vm::new();
        assert!(vm.execute(&chunk).is_ok());
        assert!(matches!(
            vm.get_global("x"),
            Ok(bytecode::Value::Number(3.0))
        ));
    }

    #[test]
    fn reports_invalid_syntax() {
        let source = "value =\n";
        assert!(run(source).is_err());
    }

    #[test]
    fn executes_loops_and_captured_variables() {
        let source = r#"total = 0
def add_to_total(value):
    total = total + value
index = 0
while index < 5:
    add_to_total(index)
    index = index + 1
"#;
        let mut vm = Vm::new();
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        assert!(vm.execute(&compile(&statements)).is_ok());
        assert!(matches!(
            vm.get_global("total"),
            Ok(bytecode::Value::Number(10.0))
        ));
    }

    #[test]
    fn parses_python_style_elif_and_booleans() {
        let source = r#"if False:
    result = 1
elif True:
    result = 2
else:
    result = 3
"#;
        let mut vm = Vm::new();
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        assert!(vm.execute(&compile(&statements)).is_ok());
        assert!(matches!(
            vm.get_global("result"),
            Ok(bytecode::Value::Number(2.0))
        ));
    }

    #[test]
    fn checks_annotated_function_signatures() {
        let source = r#"def add(a: number, b: number) -> number:
    return a + b
result: number = add(2, 3)
"#;
        let mut vm = Vm::new();
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let mut checker = typechecker::TypeChecker::new();
        assert!(checker.check(&statements).is_ok());
        assert!(vm.execute(&compile(&statements)).is_ok());
        assert!(matches!(
            vm.get_global("result"),
            Ok(bytecode::Value::Number(5.0))
        ));
    }

    #[test]
    fn rejects_incompatible_annotated_arguments() {
        let source = r#"def twice(value: number) -> number:
    return value * 2
result = twice("not a number")
"#;
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let mut checker = typechecker::TypeChecker::new();
        assert!(checker.check(&statements).is_err());
    }

    #[test]
    fn infers_variable_types_and_rejects_conflicting_assignments() {
        let source = "value = 1\nvalue = \"not a number\"\n";
        assert!(run(source).is_err());
    }

    #[test]
    fn preserves_type_information_across_repl_inputs() {
        let mut checker = typechecker::TypeChecker::new();
        let mut vm = Vm::new();
        run_in_vm("value: number = 4\n", &mut vm, &mut checker).unwrap();
        run_in_vm("print(value)\n", &mut vm, &mut checker).unwrap();
        assert!(run_in_vm("value = \"wrong\"\n", &mut vm, &mut checker).is_err());
    }

    #[test]
    fn executes_numeric_functions_with_native_code() {
        let source = r#"def fib(n: number) -> number:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

print(fib(10))
"#;
        assert!(run_native(source).is_ok());
    }

    #[test]
    fn compiles_native_loops_and_boolean_functions() {
        let source = r#"def below_five(value: number) -> bool:
    return value < 5

def is_negative(value: number) -> bool:
    return not (value > 0)

def sum_to_limit() -> number:
    total = 0
    index = 0
    while below_five(index):
        total = total + index
        index = index + 1
    return total

if below_five(1):
    print(sum_to_limit())
if is_negative(-1):
    print(7)
"#;
        assert!(run_native(source).is_ok());
    }

    #[test]
    fn native_backend_rejects_unsupported_string_values() {
        let source = "print(\"hello\")\n";
        assert!(run_native(source).is_err());
    }

    #[test]
    fn builds_a_standalone_native_executable() {
        use std::process::Command;
        use std::time::{SystemTime, UNIX_EPOCH};

        let source = include_str!("../examples/hello.luma");
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let executable =
            std::env::temp_dir().join(format!("luma-aot-{}-{nonce}", std::process::id()));
        build_native(source, &executable).unwrap();
        let result = Command::new(&executable).output().unwrap();
        std::fs::remove_file(executable).unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout), "55\n");
    }

    #[test]
    fn benchmarks_repeated_vm_and_native_execution() {
        let source = r#"def fib(n: number) -> number:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

fib(15)
"#;
        assert!(benchmark(source, 2).is_ok());
        assert!(benchmark(source, 0).is_err());
    }
}
