# Errors, exit codes and limits

This page lists ScytheC source diagnostic IDs. CLI and I/O failures can
return a plain error without an ID. Update it in the same commit that
adds or changes a code. The first diagnostic stops the check, so fix it and
check again. Add `--json` for exact spans, related definitions and suggested edits.

Run `scythe explain E0302` to look up a diagnostic ID offline.
Add `--json` for the code, meaning and advice. An unknown ID exits with
status 2. The lookup needs no source file, toolchain or network connection.

**Repair** means Reaper can propose a correction in some cases. The rules
check specific ambiguity patterns. A unique candidate can still differ
from the author's intent. Check the preview and the assertions. Applying
requires fresh passing tests that exercise every edited expression.

## Lexical

| Code | Meaning | What to do |
| --- | --- | --- |
| E0101 | Unexpected character | Remove it. Names use ASCII letters, digits and `_` |
| E0102 | Zero byte inside a string | Remove the byte |
| E0103 | Unknown escape in a string | Use `\n`, `\t`, `\r`, `\"` or `\\` |
| E0104 | String has no closing quote | Close it on the same line |
| E0105 | Incomplete decimal | Use `0.5` or `5.0`. Ranges use `..` or `..=` |
| E0106 | Missing exponent digits | Complete the exponent as in `4e-5` |
| E0107 | Invalid numeric suffix | Use `f32` or `f64`, or omit it |

## Syntax

| Code | Meaning | What to do |
| --- | --- | --- |
| E0201 | A different token was expected | Read the expected and found values |
| E0202 | Not a type | Use `int`, `float` (`f64`), `f32`, `bool`, `str` or a declared struct. A result can also be `void` |
| E0203 | Integer too large | Stay within the signed 64-bit range |
| E0204 | Statement did not end | Start a new line or add `;` |
| E0205 | Invalid assignment target | Assign to a variable or one of its fields. Use `==` to compare |
| E0206 | Code nested too deeply | Move part of it into a local or a function |
| E0207 | Missing `)` | Close the parenthesis. **Repair** |
| E0208 | `=>` used as a comparison | Write `>=`. **Repair** |
| E0209 | Test name blank or contains control characters | Give the test a readable name |
| E0210 | Missing `}` | Close the block shown in the note |
| E0211 | Struct name starts with a lowercase letter or underscore | Start it with `A` to `Z` |
| E0212 | Struct used as a field type | Not supported yet. Use a numeric, `bool` or `str` field |
| E0213 | More tokens follow the variable in a `mut` argument | Pass a whole variable, as in `damage(mut player, 25)` |
| E0214 | Invalid float token | Defensive parser error. Malformed source normally gets E0105, E0106 or E0107 from the lexer |
| E0215 | Literal overflows its width | Use a smaller value or a wider type |
| E0216 | Nonzero literal rounds to zero | Check the exponent and precision |

## Names

| Code | Meaning | What to do |
| --- | --- | --- |
| E0301 | Name already defined | Rename one. This covers functions, structs, fields, tests, variables and repeated initializers |
| E0302 | Unknown variable | Check the spelling or define it with `let` before use. For example, `return health - damgae` may need `damage`. **Repair** for reads only |
| E0303 | Unknown function | Check the name and argument count. **Repair** |
| E0304 | Assignment to a `for` counter | Use a separate `let` |
| E0305 | Struct has no such field | Check the struct. **Repair** for reads only |
| E0306 | Constructor type missing during checking | Defensive check for inconsistent syntax trees. Unknown type annotations from source give E0202. An unknown constructor can give E0204 |

## Types

| Code | Meaning | What to do |
| --- | --- | --- |
| E0401 | Wrong type | Compare the expected and found types. For example, use `float(count) / 2.0` to divide an integer count by a decimal. Conversions are explicit |
| E0402 | Function returns no value | Call it on its own line |
| E0403 | Wrong number of arguments | Check the expected count. User functions also have a declaration note |
| E0404 | Struct has no fields | Add at least one |
| E0405 | Field access on a value that is not a struct | Use the value directly |
| E0406 | Whole structs compared | Compare individual fields |
| E0407 | Field not initialized | Give every field a value |
| E0408 | Struct passed to `print` | Print one field at a time |

## Control flow and entry point

| Code | Meaning | What to do |
| --- | --- | --- |
| E0501 | Function can end without returning | Return on every path, including after loops |
| E0502 | Statement can never run | Remove it or move it before the `return`, `break` or `continue` |
| E0503 | Standalone expression is not a call | Store the result or use a call such as `print(...)`. Check for side effects before removing it |
| E0504 | `break` or `continue` outside a loop | Move it into a loop |
| E0601 | No `main` to run | Add `fn main()`, or use `scythe test` |
| E0602 | Invalid `main` | Take no arguments and return nothing or an `int` |

## Mutation

| Code | Meaning | What to do |
| --- | --- | --- |
| E0701 | Change to a read-only struct parameter | Put `mut` on the parameter and on the argument |
| E0702 | `mut` where it is not accepted | Remove it, or make the parameter `mut` |
| E0703 | `mut` missing from an argument | Write `mut name` at the call |
| E0704 | Variable used again beside its own `mut` argument | Save the other value with `let` first |

## Lint warnings

| Code | Meaning | What to do |
| --- | --- | --- |
| W0001 | No call path from `main` or a test reaches this function | Check the spelling at the intended call site. Add a meaningful test or remove the function if obsolete |

`scythe lint` checks all branches and follows calls through recursion.
It skips this warning in files without `main` or tests. Warnings exit 1
for lint and do not prevent a build. Use `scythe explain W0001` for advice.
`scythe fmt --check` also exits 1 when formatting would change the source.

## Runtime errors

A standalone executable reports these on standard error and exits with status 1.
`scythe run --json` captures that stream in `stderr`.
Arithmetic, conversion and assertion failures include the line. Input and `random` failures
do not.

| Message | Cause |
| --- | --- |
| `assertion failed` | An `assert` was false |
| `integer overflow` | A result did not fit in 64 bits, including `MIN / -1` and `MIN % -1` |
| `division by zero`, `remainder by zero` | An integer divisor was zero |
| `expected an integer but input ended` | `read_int` reached the end of input |
| `expected a decimal integer` | `read_int` found other text |
| `unexpected character after integer` | Input such as `12abc` |
| `integer input is out of range` | The number did not fit in 64 bits |
| `expected a float but input ended` | `read_float` found no token |
| `expected a decimal float` | A token included unsupported characters or invalid decimal syntax |
| `float input exceeds 255 bytes` | Supply a shorter token |
| `float input is out of range` | The value overflowed or a nonzero input rounded to zero |
| `cannot convert a non-finite or out-of-range float to int` | Check finiteness and [conversion bounds](../LANGUAGE_SPEC.md#floating-point) before `int(x)` |
| `random requires a positive upper bound` | `random` was given zero or less |

Very deep recursion can exhaust the stack. The process may terminate without
a Scythe message. A recursive debug build on Linux gave status 139.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | A diagnostic, failed test, refused repair, build failure or runtime error |
| 2 | Invalid command line, or `scythe test` found no tests |

`scythe run` propagates the program's exit status. Linux exposes the low
eight bits, so a program can also exit 1 or 2 intentionally. On Unix a
signal maps to 128 plus the signal number. In JSON, `status` on a run means
the child ran. On Windows the JSON status retains the signed 32-bit child code, while the
CLI exit code uses the low eight bits. A numeric status alone cannot
distinguish a signal from an
explicit return of the same value.

A successful `repair` can mean no edit, a preview without tests, or a
verified candidate. Inspect `verified`, `applied` and `edits` separately.
An uncovered edit cannot be written, even after a successful preview.

## Limits

| Limit | Value |
| --- | --- |
| Time per test | 5 seconds of execution. Case status 124 on timeout, overall command status 1 |
| Output per test | 1 MiB per stream. The runner reads up to one extra byte to detect overflow, then fails that case |
| Edits per repair | 16 |
| Parser depth | Shared block and expression depth up to 64. The outer function block starts at 0 and its statement expression starts at 1 |
| Expression tree | Pratt parser height up to 128. A flat sum with 128 terms passes, 129 is too tall |
