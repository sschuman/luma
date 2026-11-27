mod ast;
mod bytecode;
mod lexer;
mod module_loader;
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

const USAGE: &str = "\
Usage:
  luma [OPTIONS] <file.luma>
  luma --native <file.luma>
  luma --build <file.luma> <output>
  luma --bench <file.luma> [iterations]
  luma

Options:
  -h, --help       Show this help
  -V, --version    Show the Luma version
      --native     Run supported code with the experimental native JIT
      --build      Build a standalone Unix executable (requires cc)
      --bench      Compare VM and native execution
";

#[cfg(test)]
fn run(source: &str) -> Result<(), String> {
    let mut vm = Vm::new();
    let mut checker = typechecker::TypeChecker::new();
    run_in_vm(source, &mut vm, &mut checker)
}

fn run_file(path: &Path, source: &str) -> Result<(), String> {
    execute_file(path, source).map(|_| ())
}

fn execute_file(path: &Path, source: &str) -> Result<Vm, String> {
    let statements = module_loader::resolve(path, source)?;
    let mut checker = typechecker::TypeChecker::new();
    checker.check(&statements)?;
    let mut vm = Vm::new();
    vm.execute(&compile(&statements))?;
    Ok(vm)
}

fn with_source_file<T>(
    path: &str,
    execute: impl FnOnce(&Path, &str) -> Result<T, String>,
) -> Result<T, String> {
    let source =
        fs::read_to_string(path).map_err(|error| format!("could not read '{path}': {error}"))?;
    execute(Path::new(path), &source).map_err(|error| {
        if has_source_path_diagnostic(&error) {
            error
        } else {
            format!("{path}:{error}")
        }
    })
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
        .filter(|statement| matches!(statement.kind(), ast::Statement::Function(..)))
        .cloned()
        .collect();
    let executable: Vec<_> = statements
        .iter()
        .filter(|statement| !matches!(statement.kind(), ast::Statement::Function(..)))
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
    match statement.kind() {
        ast::Statement::Located(_, statement) => contains_print(statement),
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

    if matches!(first_arg.as_str(), "-h" | "--help") {
        println!("{USAGE}");
        return;
    }
    if matches!(first_arg.as_str(), "-V" | "--version") {
        println!("luma {}", env!("CARGO_PKG_VERSION"));
        return;
    }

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
        let result = with_source_file(&input, |_, source| build_native(source, Path::new(&output)));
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
        let result = with_source_file(&input, |_, source| benchmark(source, iterations));
        if let Err(error) = result {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
        return;
    }

    if first_arg.starts_with('-') && first_arg != "--native" {
        eprintln!("error: unknown option '{first_arg}'\n\n{USAGE}");
        std::process::exit(2);
    }
    let native_mode = first_arg == "--native";
    let path = if native_mode {
        match args.next() {
            Some(path) => path,
            None => {
                eprintln!("error: --native requires an input file\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    } else {
        first_arg
    };
    if args.next().is_some() {
        eprintln!("error: unexpected extra argument\n\n{USAGE}");
        std::process::exit(2);
    };

    let result = with_source_file(&path, |source_path, source| {
        if native_mode {
            run_native(source)
        } else {
            run_file(source_path, source)
        }
    });
    if let Err(error) = result {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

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
    fn binds_functions_at_block_entry_for_forward_calls_and_recursion() {
        let source = r#"result = even(4)
def even(n: number) -> bool:
    if n == 0:
        return True
    return odd(n - 1)
def odd(n: number) -> bool:
    if n == 0:
        return False
    return even(n - 1)
"#;
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let mut checker = typechecker::TypeChecker::new();
        checker.check(&statements).unwrap();
        let mut vm = Vm::new();
        vm.execute(&compile(&statements)).unwrap();
        assert!(matches!(
            vm.get_global("result"),
            Ok(bytecode::Value::Boolean(true))
        ));
    }

    #[test]
    fn rejects_undefined_names() {
        let source = "print(missing)\n";
        assert!(run(source).is_err());
    }

    #[test]
    fn rejects_bindings_from_maybe_skipped_branches_and_loops() {
        for source in [
            "if False:\n    value = 1\nprint(value)\n",
            "while False:\n    value = 1\nprint(value)\n",
        ] {
            assert!(run(source).unwrap_err().contains("undefined name 'value'"));
        }
    }

    #[test]
    fn retains_bindings_defined_in_both_conditional_branches() {
        let source = "if False:\n    value = 1\nelse:\n    value = 2\nprint(value)\n";
        assert!(run(source).is_ok());
    }

    #[test]
    fn retains_bindings_from_the_only_reachable_conditional_branch() {
        let source = r#"def choose(flag: bool) -> number:
    if flag:
        return 0
    else:
        value = 2
    return value
result = choose(False)
"#;
        assert!(run(source).is_ok());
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
    fn imports_math_and_text_standard_modules() {
        let source = r#"import math
from text import len, upper
root = math.sqrt(81)
length = len("Lūma")
shout = upper("luma")
"#;
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let mut checker = typechecker::TypeChecker::new();
        checker.check(&statements).unwrap();
        let mut vm = Vm::new();
        vm.execute(&compile(&statements)).unwrap();
        assert!(matches!(
            vm.get_global("root"),
            Ok(bytecode::Value::Number(9.0))
        ));
        assert!(matches!(
            vm.get_global("length"),
            Ok(bytecode::Value::Number(4.0))
        ));
        assert!(matches!(
            vm.get_global("shout"),
            Ok(bytecode::Value::String(value)) if value == "LUMA"
        ));
    }

    #[test]
    fn compares_functions_and_modules_by_identity() {
        let source = r#"def first() -> number:
    return 1
def second() -> number:
    return 1
same = first
same_function = first == same
different_function = first == second
import math
same_module = math == math
from math import abs
same_builtin = abs == math.abs
"#;
        let mut parser = Parser::new(source).unwrap();
        let statements = parser.parse().unwrap();
        let mut checker = typechecker::TypeChecker::new();
        checker.check(&statements).unwrap();
        let mut vm = Vm::new();
        vm.execute(&compile(&statements)).unwrap();
        for (name, expected) in [
            ("same_function", true),
            ("different_function", false),
            ("same_module", true),
            ("same_builtin", true),
        ] {
            assert!(matches!(
                vm.get_global(name),
                Ok(bytecode::Value::Boolean(value)) if value == expected
            ));
        }
    }

    #[test]
    fn rejects_unknown_standard_library_members() {
        let source = "from math import missing\n";
        assert_eq!(
            run(source).unwrap_err(),
            "1:1: module 'math' has no member 'missing'"
        );
    }

    #[test]
    fn native_backend_reports_unsupported_imports() {
        assert_eq!(
            run_native("import math\n").unwrap_err(),
            "imports are not supported by the native backend"
        );
    }

    #[test]
    fn resolves_relative_luma_modules_and_imported_names() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("luma-module-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(
            directory.join("helpers.luma"),
            "import math\ndef double(value: number) -> number:\n    return math.floor(value * 2)\n",
        )
        .unwrap();
        let source =
            "import helpers\nfrom helpers import double\nresult = helpers.double(5) + double(6)\n";
        let main_path = directory.join("main.luma");
        std::fs::write(&main_path, source).unwrap();

        let result = execute_file(&main_path, source);
        std::fs::remove_dir_all(&directory).unwrap();
        let vm = result.unwrap();
        assert!(matches!(
            vm.get_global("result"),
            Ok(bytecode::Value::Number(22.0))
        ));
    }

    #[test]
    fn rejects_circular_luma_module_imports() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "luma-module-cycle-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("first.luma"), "import second\n").unwrap();
        std::fs::write(directory.join("second.luma"), "import first\n").unwrap();
        let source = "import first\n";
        let main_path = directory.join("main.luma");
        std::fs::write(&main_path, source).unwrap();

        let result = module_loader::resolve(&main_path, source);
        std::fs::remove_dir_all(&directory).unwrap();
        assert!(result.unwrap_err().contains("circular module import"));
    }

    #[test]
    fn reports_invalid_syntax() {
        let source = "value =\n";
        assert!(run(source).is_err());
    }

    #[test]
    fn reports_lexer_errors_with_line_and_column() {
        let source = "if True:\n    x = @\n";
        let mut parser = Parser::new(source).unwrap();
        assert_eq!(parser.parse().unwrap_err(), "2:9: unexpected character '@'");
    }

    #[test]
    fn rejects_unknown_string_escapes_and_physical_newlines() {
        let unknown_escape = Lexer::new("\"bad\\q\"").next_token().unwrap_err();
        assert!(unknown_escape.contains("unknown escape sequence"));

        let multiline = Lexer::new("\"first\nsecond\"").next_token().unwrap_err();
        assert_eq!(multiline, "1:7: newline in string literal");
    }

    #[test]
    fn reports_parser_errors_with_line_and_column() {
        let source = "value =\n";
        let mut parser = Parser::new(source).unwrap();
        assert_eq!(parser.parse().unwrap_err(), "1:8: expected expression");
    }

    #[test]
    fn reports_type_errors_with_line_and_column() {
        let source = "value = missing\n";
        assert_eq!(run(source).unwrap_err(), "1:1: undefined name 'missing'");
    }

    #[test]
    fn reports_runtime_errors_with_line_and_column() {
        let source = "def add(a, b):\n    return a + b\nadd(\"x\", 1)\n";
        assert_eq!(
            run(source).unwrap_err(),
            "2:5: operator '+' requires two numbers or two strings"
        );
    }

    #[test]
    fn prefixes_source_errors_with_the_input_path() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/hello.luma");
        let error = with_source_file::<()>(path.to_str().unwrap(), |_, _| {
            Err("2:5: type error".to_string())
        })
        .unwrap_err();
        assert_eq!(error, format!("{}:2:5: type error", path.display()));
    }

    #[test]
    fn reports_imported_module_type_and_runtime_errors_with_the_module_path() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "luma-module-diagnostic-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let module_path = directory.join("broken.luma");
        let main_path = directory.join("main.luma");
        std::fs::write(&main_path, "import broken\n").unwrap();
        std::fs::write(&module_path, "value = ghost.name\n").unwrap();
        let canonical_module_path = module_path.canonicalize().unwrap();
        let resolver_error = with_source_file(main_path.to_str().unwrap(), |path, source| {
            run_file(path, source)
        })
        .unwrap_err();
        assert_eq!(
            resolver_error,
            format!(
                "{}:1:1: undefined module 'ghost'",
                canonical_module_path.display()
            )
        );

        std::fs::write(&module_path, "value: number = \"wrong\"\n").unwrap();
        let type_error = with_source_file(main_path.to_str().unwrap(), |path, source| {
            run_file(path, source)
        })
        .unwrap_err();
        assert_eq!(
            type_error,
            format!(
                "{}:1:1: variable initializer has type string, expected number",
                canonical_module_path.display()
            )
        );

        std::fs::write(&module_path, "value = 1 + \"wrong\"\n").unwrap();
        let runtime_error = with_source_file(main_path.to_str().unwrap(), |path, source| {
            // Bypass static checking to exercise VM location propagation.
            let statements = module_loader::resolve(path, source)?;
            let mut vm = Vm::new();
            vm.execute(&compile(&statements))
        })
        .unwrap_err();
        assert!(
            runtime_error.starts_with(&format!("{}:1:1: ", canonical_module_path.display())),
            "{runtime_error}"
        );
        std::fs::remove_dir_all(&directory).unwrap();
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
    #[cfg(unix)]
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
