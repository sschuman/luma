# Luma

Luma is a work-in-progress general-purpose programming language implemented in Rust. Programs can run on a stack-based bytecode VM or compile to native code with Cranelift.

## Run a program

```sh
cargo run -- examples/hello.luma
```

JIT-compile and execute the supported statically typed subset as native machine code:

```sh
cargo run -- --native examples/hello.luma
```

Build a standalone executable for the host:

```sh
cargo run -- --build examples/hello.luma ./hello
./hello
```

Both native modes currently support explicitly typed number/bool function parameters and returns, numeric printing, and arithmetic/control flow. They reject unsupported constructs; the regular VM still handles strings, closures, and unannotated function signatures. Standalone builds use the system `cc` linker and target the current host.

Compare repeated VM and native execution on a print-free workload. Use a release build for representative Rust-side timings:

```sh
cargo run --release -- --bench examples/fib_benchmark.luma 5
```

The report separates native JIT compilation from execution; it excludes parsing and type checking.

## Language v0.3

Luma uses Python-like indentation and currently supports:

- Numeric, string, and boolean literals
- Variable assignment
- Inferred local variable types and optional function/variable annotations
- Arithmetic and comparison operators
- `if`/`elif`/`else` and `while`
- `def` functions and `return`
- `print(...)`

The bytecode VM, gradual type checker, and native compiler do not guarantee Rust-equivalent performance. Expanding the native subset remains future work. Unannotated function parameters remain dynamically typed.

Example:

```luma
def fib(n: number) -> number:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

print(fib(10))
```

Annotated functions are checked before execution:

```luma
def add(a: number, b: number) -> number:
    return a + b

result: number = add(2, 3)
```
