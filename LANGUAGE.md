# Luma Language Specification

This document defines the proposed Luma 1.0 language contract for the bytecode VM. Language behavior described here is intended to remain compatible throughout the 1.x series. Native compilation remains experimental and is not part of that compatibility guarantee.

## Source and layout

Luma source files are UTF-8 text with the `.luma` extension. Newlines separate statements except inside parentheses, where they are ignored. Blocks begin after a colon and a newline and use spaces for indentation; tabs are not allowed for indentation. Indentation widths must match an enclosing block. Blank lines and `#` or `//` comments are ignored anywhere outside strings. Empty blocks are invalid. Semicolons are not statement separators.

Imports are module-level declarations and must appear before other statements:

```luma
import helpers
from helpers import greet

print(helpers.greet("Luma"))
print(greet("world"))
```

`import name` and `from name import item, other` load `name.luma` beside the importing file. A local module is initialized once per program; circular imports are rejected. Imports must be at the start of a file, before other statements. Local-file imports work in ordinary file execution, not in the REPL, benchmark mode, or native modes. Module names are single identifiers; package directories, dotted module paths, and import aliases are not supported. The built-in `math` and `text` modules do not require files.

## Lexical forms

- Identifiers begin with an ASCII letter or `_`; later characters may also be digits.
- Numbers require leading decimal digits and may have a fractional part; they are represented as IEEE-754 64-bit floats. A leading minus is a unary operator. Exponent notation and numeric separators are not supported.
- Strings use double quotes and cannot contain physical newlines. The recognized escapes are `\n`, `\r`, `\t`, `\"`, and `\\`; unknown escapes are errors.
- `true`/`True` and `false`/`False` are boolean literals.
- `def` and `fn` are equivalent function-definition keywords.

## Statements and types

The VM supports variable declarations and assignments, expressions, `print`, function definitions and returns, `if`/`elif`/`else`, and `while`. A function body and each conditional or loop body must be nonempty. Blocks do not create a new scope.

Declarations use `let name = expression` or `let name: type = expression`; an annotation may also follow the name without `let` (`name: type = expression`). Assignment uses `name = expression` and also creates a binding if no binding exists. Assignment targets are identifiers only. `print expression` is a statement; parentheses around the expression are optional.

The type names are `number`, `bool`, `string`, and `unit`. `float` and `int` alias `number`; `boolean` aliases `bool`; `str` aliases `string`; `none` aliases `unit`. Annotations are optional. Local values are inferred where possible; unannotated function parameters have the internal `unknown` type, which is compatible with any type and may defer operation checks to runtime. Variable and function annotations are statically checked when types are known and are not enforced by the VM. A bare `return` and falling off the end of a function produce `unit`; `unit` has no literal syntax. An explicitly non-`unit` function return type requires every continuing path to return a value. Unannotated function return types are inferred where possible; conflicting or incomplete return paths can produce `unknown`.

Function definitions are bound at the start of their enclosing block, allowing forward calls and mutual recursion. Functions are closures over their surrounding environment. Assignment updates the nearest existing binding; if none exists, it creates a binding in the current function or module scope. Parameters are local to a function. A name introduced by an `if` is visible afterward only if every branch that can continue binds it; a branch that returns need not bind it. Names first bound in a `while` body are not visible afterward because the loop may not execute. Types of existing bindings modified in a loop are merged with their pre-loop types; differing types produce `unknown`. A name bound with different types on continuing `if` branches also has type `unknown`.

## Expressions

From lowest to highest precedence: assignment, equality (`==`, `!=`), comparison (`<`, `<=`, `>`, `>=`), addition/subtraction, multiplication/division, unary `-` and `not`/`!`, then calls and member access. Assignment associates right-to-left and other binary operators associate left-to-right. Calls and member access may be chained. Parentheses group expressions. There are no `and`/`or` operators, short-circuit operators, exponentiation, or remainder operator.

Call arguments and binary operands are evaluated left-to-right. `+` adds two numbers or concatenates two strings. `-`, `*`, and `/` operate on numbers using IEEE-754 arithmetic, including its infinities and NaN behavior. Known operands of equality must have compatible types. Numbers, booleans, strings, and `unit` compare by value; functions compare by identity, and modules and built-in functions compare by name or operation. Ordering comparisons operate on numbers. `not` uses VM truthiness: only `false` and `unit` are false-like; all other values are true-like. `if` and `while` conditions must have type `bool` when known; an `unknown` condition is evaluated using VM truthiness.

## Standard library

- `math.abs(number)`, `math.sqrt(number)`, `math.floor(number)`, and `math.ceil(number)` return numbers.
- `text.len(string)` returns the number of Unicode scalar values, not grapheme clusters.
- `text.upper(string)` and `text.lower(string)` return Unicode case-converted strings.

The same functions can be imported directly with `from math import sqrt`, for example.

`print` writes one value followed by a newline. It prints strings without quotes, booleans as `true`/`false`, `unit` as `unit`, functions and built-ins as `<function>`, and modules as `<module name>`. Integral-valued numbers are printed without a fractional suffix.

## Backends and diagnostics

The bytecode VM is the stable execution model. Lexer, parser, type-checker, module-loader, and VM runtime errors report line and column; file execution also identifies the source file, including imported modules. Columns count Unicode scalar values. Runtime errors stop execution; the language has no exception-handling syntax.

Native JIT and standalone compilation are experimental, support only a limited subset, and do not support imports. Standalone compilation requires a Unix host and system C compiler. Their output and compatibility are outside the 1.0 language contract.
