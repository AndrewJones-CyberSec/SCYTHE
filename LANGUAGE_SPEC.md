# Scythe 0.0.1-dev

This draft defines the initial single-file language. The examples and tests
record which parts work. Only source with a successful check reaches LLVM.

## Syntax

A UTF-8 `.scy` file contains functions and named tests. Line comments start
with `//`. Names start with an ASCII letter or underscore and continue with
letters, digits or underscores. Names are case sensitive. A newline, semicolon
or closing brace ends a simple statement. Blocks have braces.

```scythe
fn add(a: int, b: int) -> int {
    return a + b
}

fn main() {
    let score = add(19, 23)
    print(score)
}

test "addition" {
    assert add(2, 3) == 5
}
```

```text
file       = (function | test)+
function   = "fn" NAME "(" [params] ")" ["->" type] block
params     = NAME ":" type ("," NAME ":" type)* [","]
test       = "test" STRING block
block      = "{" statement* "}"
statement  = "let" NAME [":" type] "=" expression
           | NAME ("=" | "+=" | "-=" | "*=" | "/=" | "%=") expression
           | "return" [expression] | "assert" expression | call
           | "if" expression block ["else" (block | if-statement)]
           | "while" expression block | "break" | "continue"
           | "for" NAME "in" expression (".." | "..=") expression block
call       = NAME "(" [expression ("," expression)* [","]] ")"
```

Expressions use literals, variable names, parentheses and function calls.
Operators in increasing precedence are `||`, `&&`, `== !=`, `< <= > >=`,
`+ -`, `* / %` and prefix `- !`. Binary operators associate left. Operands
and call arguments evaluate left to right. Boolean AND and OR short-circuit.

## Values and control flow

- `int` is a checked signed 64-bit integer. Overflow, zero divisors and
  both `MIN / -1` and `MIN % -1` trap even in optimized builds. Quotients
  truncate toward zero. Remainders have the dividend's sign when nonzero.
- `bool` is `true` or `false`. Conditions and assertions require booleans.
- `str` is an immutable UTF-8 string literal or reference to one. A string
  can contain `\n`, `\r`, `\t`, `\"` and `\\` escapes. Embedded NUL is
  rejected. Equality compares content. No heap ownership is exposed yet.
- No implicit conversions. `==` and `!=` compare like types. Ordering and
  arithmetic require integers. `void` means no return value.
- Every local has an initializer. `let` infers a fixed type and permits
  reassignment. An inner block may shadow an outer binding. Functions are
  visible file-wide, including recursive calls. Parameters are passed by
  value. Non-void functions must return on every path the checker tracks.
- `for i in a..b` counts up with an exclusive end. `..=` includes the end.
  Both bounds evaluate exactly once before the loop. Empty descending ranges
  run zero iterations. The iterator is read-only. `continue` advances it.
- A program starts at `fn main()` (status 0) or `fn main() -> int` (status
  returned to the host). Libraries and tests can be checked without an entry.
  Each named test runs in a separate process. Failed assertions stop that
  process. A test run never calls the program entry automatically.

## Built-ins

| Call | Behavior |
| --- | --- |
| `print(value)` | Write one int, bool or str and a newline |
| `read_int()` | Read one whitespace-delimited signed decimal integer. Trap on malformed input, EOF or overflow |
| `min(a, b)`, `max(a, b)` | Return the smaller or larger integer |
| `random(upper)` | Return a game random integer in `0..upper`. Trap if upper is nonpositive |

The initial host is 64-bit Linux. Integer exit codes are subject to host
limits. Traps write to standard error and exit with status 1.
