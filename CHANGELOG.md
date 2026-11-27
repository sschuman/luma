# Changelog

Notable user-facing changes are recorded here.

## [1.0.0] - Unreleased

### Added

- Stable bytecode VM for the Luma 1.0 language specification.
- Gradual type checking, source-positioned diagnostics, and flat local module imports.
- Built-in `math` and `text` modules.
- Experimental Cranelift JIT and standalone native compilation.
- Linux, macOS, and Windows CI coverage.

### Compatibility

- The bytecode VM is the stable execution model. Native JIT and standalone output are experimental and may change independently.
- Local modules are single `.luma` files beside the importing file; package directories and aliases are not supported.
