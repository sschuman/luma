# Luma Language Specification (Draft)

This draft describes the current bytecode VM and the intended Luma 1.0 contract. It is not a stability promise yet. Items labeled unsupported or experimental may change before 1.0.

## Source and layout

Luma source files are UTF-8 text with the `.luma` extension. Newlines separate statements except inside parentheses, where they are ignored. Blocks begin after a colon and a newline and use spaces for indentation; tabs are not allowed for indentation. Blank lines and `#` or `//` comments are ignored anywhere outside strings. Empty blocks are invalid.

Imports are module-level declarations and must appear before other statements:

```luma
import helpers
from helpers import greet

print(helpers.greet("Luma"))
print(greet("world"))
```

`import name` and `from name import item, other` load `name.luma` beside the importing file. A module is initialized once per program. Circular imports are rejected. Module names are currently single identifiers; package directories, dotted module paths, and import aliases are not supported. The built-in `math` and `text` modules do not require files.

## Lexical forms

- Identifiers begin with an ASCII letter or `_`; later characters may also be digits.
- Numbers are decimal values represented as IEEE-754 64-bit floats. A leading minus is a unary operator. Exponent notation is not currently supported.
- Strings use double quotes. The recognized escapes are `\n`, `\r`, `\t`, `\"`, and `\\`.
- An unrecognized escape currently discards the backslash and keeps the following character; this behavior is not frozen.
- Physical newlines inside a string are currently accepted but are not part of the frozen language contract.
- `true`/`True` and `false`/`False` are boolean literals.
- `def` and `fn` are equivalent function-definition keywords.

## Statements and types

The current VM supports variable declarations and assignments, expressions, `print`, function definitions and returns, `if`/`elif`/`else`, and `while`. A function body and each conditional or loop body must be nonempty. Blocks do not create a new scope.

The type names are `number`, `bool`, `string`, and `unit`. `float` and `int` alias `number`; `boolean` aliases `bool`; `str` aliases `string`; `none` aliases `unit`. Annotations are optional. Local values are inferred where possible; unannotated function parameters have the internal `unknown` type, which is compatible with any type and may defer operation checks to runtime. Function annotations are statically checked when types are known and are not enforced by the VM. A bare `return` and falling off the end of a function produce `unit`. Unannotated function return types are inferred where possible; conflicting or incomplete return paths can produce `unknown`.

Functions are closures over their surrounding environment. Assignment updates the nearest existing binding; if none exists, it creates a binding in the current scope. Parameters and local variables are scoped to a function. A name introduced by an `if` is visible afterward only if every branch that can continue binds it; a branch that returns need not bind it. Names first bound in a `while` body are not visible afterward because the loop may not execute. A name bound with different types on continuing branches has type `unknown`. The checker requires conditions to have type `bool` when that type is known; `unknown` conditions are allowed and evaluated using VM truthiness. Function annotations are checked statically when argument and return types are known.

## Expressions

From lowest to highest precedence: assignment, equality (`==`, `!=`), comparison (`<`, `<=`, `>`, `>=`), addition/subtraction, multiplication/division, unary `-` and `not`/`!`, then calls and member access. Assignment associates right-to-left; other binary operators associate left-to-right. Parentheses group expressions.

`+` adds two numbers or concatenates two strings. `-`, `*`, and `/` operate on numbers. Numbers, booleans, strings, and `unit` compare by value; functions compare by identity, and modules and built-in functions compare by name or operation. Ordering comparisons operate on numbers. `not` uses VM truthiness: only `false` and `unit` are false-like; all other values are true-like. `if` and `while` conditions must nevertheless have type `bool`.

## Standard library

- `math.abs(number)`, `math.sqrt(number)`, `math.floor(number)`, and `math.ceil(number)` return numbers.
- `text.len(string)` returns the number of Unicode scalar values, not grapheme clusters.
- `text.upper(string)` and `text.lower(string)` return Unicode case-converted strings.

The same functions can be imported directly with `from math import sqrt`, for example.

## Backends and diagnostics

The bytecode VM is the intended stable execution model. Lexer, parser, type-checker, and VM runtime errors report line and column; file execution also identifies the source file, including imported modules. Native JIT and standalone compilation are experimental, support a limited typed subset, and do not support imports.

The specification remains incomplete: package-directory imports, a larger standard library, and additional syntax and semantics must be decided and tested before a stable 1.0 release.
