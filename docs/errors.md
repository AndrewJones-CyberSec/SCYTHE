# Errors, exit codes and limits

A lookup for every code that ScytheC reports. Update it in the same commit that
adds or changes a code. The first diagnostic stops the check, so fix it and
check again. Add `--json` for exact spans, related definitions and suggested edits.

**Repair** means Reaper can propose a correction in some cases. It declines
whenever more than one answer is possible.

## Lexical

| Code | Meaning | What to do |
| --- | --- | --- |
| E0101 | Unexpected character | Remove it. Names use ASCII letters, digits and `_` |
| E0102 | Zero byte inside a string | Remove the byte |
| E0103 | Unknown escape in a string | Use `\n`, `\t`, `\r`, `\"` or `\\` |
| E0104 | String has no closing quote | Close it on the same line |

## Syntax

| Code | Meaning | What to do |
| --- | --- | --- |
| E0201 | A different token was expected | Read the expected and found values |
| E0202 | Not a type | Use `int`, `bool`, `str` or a declared struct. A result can also be `void` |
| E0203 | Integer too large | Stay within the signed 64-bit range |
| E0204 | Statement did not end | Start a new line or add `;` |
| E0205 | Invalid assignment target | Assign to a variable or one of its fields. Use `==` to compare |
| E0206 | Code nested too deeply | Move part of it into a local or a function |
| E0207 | Missing `)` | Close the parenthesis. **Repair** |
| E0208 | `=>` used as a comparison | Write `>=`. **Repair** |
| E0209 | Test name empty or has control characters | Give the test a readable name |
| E0210 | Missing `}` | Close the block shown in the note |
| E0211 | Struct name starts in lowercase | Start it with `A` to `Z` |
| E0212 | Struct used as a field type | Not supported yet. Use `int`, `bool` or `str` fields |
| E0213 | `mut` argument is not a single variable | Pass a whole variable, as in `damage(mut player, 25)` |
| E0214 | Decimal number | Not supported yet. Use a whole number |

## Names

| Code | Meaning | What to do |
| --- | --- | --- |
| E0301 | Name already defined | Rename one. This covers functions, structs, fields, tests, variables and repeated initializers |
| E0302 | Unknown variable | Check the spelling or add a `let` above |
| E0303 | Unknown function | Check the name and argument count. **Repair** |
| E0304 | Assignment to a `for` counter | Use a separate `let` |
| E0305 | Struct has no such field | Check the struct. **Repair** for reads only |
| E0306 | Unknown struct | Declare it in this file |

## Types

| Code | Meaning | What to do |
| --- | --- | --- |
| E0401 | Wrong type | Compare the expected and found types. Nothing converts implicitly |
| E0402 | Function returns no value | Call it on its own line |
| E0403 | Wrong number of arguments | Match the declaration in the note |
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
| E0503 | Expression has no effect | Print it, store it or remove it |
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

## Runtime errors

A running program reports these on standard error and exits with status 1.
Arithmetic and assertion failures include the line. Input and `random` failures
do not.

| Message | Cause |
| --- | --- |
| `assertion failed` | An `assert` was false |
| `integer overflow` | A result did not fit in 64 bits, including `MIN / -1` |
| `division by zero`, `remainder by zero` | The right side was zero |
| `expected an integer but input ended` | `read_int` reached the end of input |
| `expected a decimal integer` | `read_int` found other text |
| `unexpected character after integer` | Input such as `12abc` |
| `integer input is out of range` | The number did not fit in 64 bits |
| `random requires a positive upper bound` | `random` was given zero or less |

Very deep recursion can exhaust the stack. The operating system then stops the
program without a Scythe message.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | A diagnostic, failed test, refused repair, build failure or runtime error |
| 2 | Invalid command line, or `scythe test` found no tests |

`scythe run` returns the program's own status, so it can be any value, including
2. A program stopped by a signal returns 128 plus the signal number. Use
`--json` when a script must tell these cases apart.

## Limits

| Limit | Value |
| --- | --- |
| Time per test | 5 seconds, then it fails with status 124 |
| Output per test | 1 MiB on each of stdout and stderr |
| Edits per repair | 16 |
| Block and expression nesting | 64 levels, with an expression height of 128 |
