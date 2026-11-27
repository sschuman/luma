# Luma: A Beginner's Tutorial

This tutorial introduces the Luma 1.0 bytecode VM. It assumes you have Rust
1.97 or newer installed.

## Install Luma

Install the published package and check that the command is available:

```sh
cargo install luma-lang --locked
luma --version
```

The package is named `luma-lang`; the command you run is `luma`. If your shell
cannot find `luma`, make sure `$HOME/.cargo/bin` is on your `PATH`.

## Run your first program

Create a file named `hello.luma`:

```luma
print("Hello, Luma!")
```

Run it from the directory containing the file:

```sh
luma hello.luma
```

Luma also has a REPL. Run `luma` without a file, enter a statement such as
`print("Hello!")`, and type `exit` to leave.

## Syntax at a glance

Luma separates statements with newlines. A colon starts a block, and
indentation (spaces, not braces or tabs) marks the block's body:

```luma
# Comments can also start with //
let count: number = 2

def double(value: number) -> number:
    if value > 0:
        return value * 2
    else:
        return 0

print(double(count))
```

This prints `4`. The `: number` and `-> number` annotations are optional when
Luma can infer the types. Strings use double quotes; supported escapes include
`\n`, `\t`, `\"`, and `\\`. Unknown escapes are errors.

## Values and variables

Luma has numbers, strings, booleans, and the `unit` return value. Numbers are
64-bit floating-point values. Use `let` to introduce a variable:

```luma
let name = "Ada"
let age: number = 36
let is_learning: bool = true

print("Hello, " + name)
print(age + 1)
```

Types can usually be inferred, but annotations such as `: number` and `: bool`
help document code and let Luma check more mistakes before running it. The
built-in types are `number`, `bool`, `string`, and `unit`. `float` and `int`
are aliases for `number`; `boolean` and `str` are also accepted aliases.

Assignment updates an existing variable:

```luma
let count = 1
count = count + 1
print(count)
```

## Decisions and loops

Use `if`, `elif`, and `else` for conditional branches. Indent each block with
spaces:

```luma
let score = 82
if score >= 90:
    print("Excellent")
elif score >= 60:
    print("Passed")
else:
    print("Keep practicing")
```

Repeat work with `while`:

```luma
let countdown = 3
while countdown > 0:
    print(countdown)
    countdown = countdown - 1

print("Go!")
```

Conditions should be booleans. Comparisons such as `score >= 60` produce a
boolean value.

## Write and call a function

Define a function with `def`, list its parameters, and optionally annotate the
parameter and return types:

```luma
def square(value: number) -> number:
    return value * value

print(square(5))
```

Functions can call other functions, including functions defined later in the
same block. A function without a returned value produces `unit`.

## Use the standard library

The built-in `math` and `text` modules provide a few useful functions:

```luma
from math import sqrt
from text import upper, len

let distance = sqrt(3 * 3 + 4 * 4)
print(distance)
print(upper("hello"))
print(len("Luma"))
```

`math` also provides `abs`, `floor`, and `ceil`. `text` also provides
`lower`. The full list is in [LANGUAGE.md](LANGUAGE.md).

## Put it together

Save this as `distance.luma` and run `luma distance.luma`. The repository also
includes a runnable example that combines the ideas in this tutorial:

```sh
luma examples/tutorial.luma
```

Expected output:

```text
Hello, Ada
37
Learning Luma
Passed
3
2
1
25
HELLO
4
5
```
The last line is the distance from `(0, 0)` to `(3, 4)`. Imports must come
before other statements in the file.

## Use a local module

Local modules are `.luma` files beside the file that imports them. For example,
save this as `greetings.luma`:

```luma
def greet(name: string) -> string:
    return "Hello, " + name
```

Then save this beside it as `main.luma`:

```luma
from greetings import greet

print(greet("world"))
```

Run `luma main.luma`. Imports must be at the top of a file. Local imports are
not available in the REPL or native modes.

## Practice

1. Change the distance program to calculate the distance from `(0, 0)` to
   `(6, 8)`.
2. Write a function that converts a Celsius temperature to Fahrenheit using
   `celsius * 9 / 5 + 32`.
3. Use a `while` loop to print the numbers from 1 through 5.

For syntax and behavior details, see the [Luma language specification](LANGUAGE.md).
The bytecode VM is stable; native JIT and standalone compilation are
experimental.
