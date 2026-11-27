# Luma

Luma is a work-in-progress general-purpose programming language implemented in Rust. Programs can run on a stack-based bytecode VM or compile to native code with Cranelift.

See [LANGUAGE.md](LANGUAGE.md) for the draft language specification.

## Run a program

```sh
cargo run -- examples/hello.luma
```

Local modules can be imported from adjacent `.luma` files:

```sh
cargo run -- examples/modules/main.luma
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

Both native modes are experimental and currently support explicitly typed number/bool function parameters and returns, numeric printing, and arithmetic/control flow. They reject unsupported constructs; the regular VM also handles strings, closures, and unannotated function signatures. Standalone builds use the system `cc` linker and target the current host.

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
- `import` and `from ... import ...` for the built-in `math` and `text` modules

The `math` module provides `abs`, `sqrt`, `floor`, and `ceil`. The `text` module provides `len` (Unicode scalar count), `upper`, and `lower`. Local imports resolve `<module>.luma` beside the importing file; imports must precede other statements. Nested module paths and package directories are not supported yet. The native backend does not support imports.

The bytecode VM and gradual type checker are the stable-runtime target; native compilation remains experimental. Luma does not guarantee Rust-equivalent performance. Unannotated function parameters remain dynamically typed.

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
