# Luma

Luma 1.0 is a Python-inspired programming language implemented in Rust. Its bytecode VM is the stable execution model and is supported on Linux, macOS, and Windows. Native JIT and standalone compilation are experimental and are not covered by the 1.x compatibility guarantee.

## Python, Luma, and Rust

Python inspired Luma's indentation-based syntax and familiar constructs, but Luma has its own grammar, semantics, type checker, and runtime; it is not a Python implementation or drop-in replacement. Luma is the language you write and run. Rust is used to implement Luma's lexer, parser, type checker, and VM—Luma is neither a Rust dialect nor transpiled to Rust, and it does not inherit Rust's ownership and borrowing rules.

See [LANGUAGE.md](LANGUAGE.md) for the versioned language specification. Luma is MIT-licensed.

New users can start with the [beginner tutorial](TUTORIAL.md). A source
extension for VS Code is available in [editors/vscode](editors/vscode/README.md).

## Install

The published Rust package is named `luma-lang`; it installs the `luma` executable:

```sh
cargo install luma-lang --locked
```

To build and install from a source checkout, use Rust 1.97 or newer:

```sh
git clone https://github.com/sschuman/luma.git
cd luma
cargo install --path . --locked
```

## Run

```sh
luma --help
luma --version
luma examples/hello.luma
```

Running `luma` without arguments starts the REPL; enter `exit` to leave it.

Local modules are single `.luma` files beside the importing file:

```sh
luma examples/modules/main.luma
```

The `math` and `text` standard modules are available without local files. Module rules and current limitations are specified in [LANGUAGE.md](LANGUAGE.md).

## Experimental native modes

`--native` JIT-compiles the supported typed subset for the host: explicitly typed numeric/boolean functions, numeric output, and arithmetic/control flow. `--build` creates a standalone host executable and requires a system C compiler; standalone builds are supported on Unix hosts. Both modes reject imports and unsupported language features. Luma does not promise Rust-equivalent performance.

The benchmark mode compares repeated VM and native execution on a print-free workload. Use a release build for representative timings; compilation time is reported separately from native execution:

```sh
luma --bench examples/fib_benchmark.luma 5
```

## Development

Luma uses Rust edition 2024 and requires Rust 1.97 or newer. From the repository root, run:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo package --locked
```

GitHub Actions runs these checks on Linux, macOS, and Windows.

Maintainer release steps are documented in [RELEASING.md](RELEASING.md).
