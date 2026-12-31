# Guidance for upcoming work

Advice for any session building Scythe. It was written from a read of `dev` at
`40ce812`, without building the compiler. [ROADMAP.md](../ROADMAP.md) decides
what to build and in what order. This page covers what to watch for on the way.
If the code has moved on or a test disagrees, trust the code and fix this page.

- [Adding a type](#adding-a-type)
- [Floating point](#floating-point)
- [Nested structs and arrays](#nested-structs-and-arrays)
- [Strings and owned memory](#strings-and-owned-memory)
- [Modules](#modules)
- [Calling C](#calling-c)
- [Benchmarks](#benchmarks)
- [Questions for the owner](#questions-for-the-owner)

## Adding a type

A new type touches more places than the compiler will point out. Exhaustive
matches catch some of them. The rest fail quietly.

| Place | What to change |
| --- | --- |
| `src/ast.rs` | `Type`, its `Display` and `Type::label` |
| `src/lexer.rs`, `src/parser.rs` | Literal syntax, `type_name` and the "Expected a type" text |
| `src/check.rs` | Operator rules in `expr`, the help in `expect`, built-in signatures |
| `src/llvm.rs` | `IrType`, literals, `binary`, unary minus, `print` dispatch in `call` |
| `runtime/runtime.c` | A `sc_print_*` function and any input function |
| `src/graph.rs`, `reject_aliases` | Walk every new expression form, or calls and aliases inside it go unseen |
| `src/cache.rs` | `pure` lists the deterministic built-ins by name |
| `src/llvm.rs` probes | A repair inside the new expression must still record a hit |

Two of these fail without an error:

- **Cache purity.** `pure` accepts only user functions, `min` and `max`. A new
  deterministic built-in that is left out makes its tests rerun every time.
  Adding one that reads input, time or randomness is worse. It lets a stale
  pass be reused.
- **Reaper operands.** `plausible_int` in the parser decides whether `=>` can be
  repaired. Literals of a new ordered type need adding there.

Finish with the language spec, the Scythe skill, [errors.md](errors.md), an
example that runs and a paired Blood case where one makes sense.

## Floating point

This is the next open item on the roadmap.

**Lexing.** `1.5` currently reaches the parser as `1`, `.`, `5` and reports
E0214. Require digits on both sides of the point, so that `0..10`, `0..=10` and
`player.health` keep their meaning. Test `1..2`, `1.0..2.0`, `1.` and `.5`.

**Types.** Operators in `check.rs` are fixed to `int`. Take the operand type
from the left side and require the right side to match. The spec rules out
implicit conversions, so `1 + 1.5` should stay an error whose help text shows
the conversion to write. A `for` range should stay integer-only.

**Lowering.** Several integer patterns are wrong for floats:

| Operation | Use | Avoid |
| --- | --- | --- |
| `-x` | `fneg` | `0 - x`, which loses negative zero |
| `!=` | `fcmp une` | `fcmp one`, which says NaN equals NaN |
| `==`, `<`, `<=`, `>`, `>=` | ordered predicates such as `oeq` and `olt` | unordered forms, which are true for NaN |
| `+ - * /` | Plain `fadd`, `fsub`, `fmul`, `fdiv` | Fast-math flags, which let results change under `--release` |
| `%` | `frem` | Assuming it links. It can become a call to `fmod`, and `native.rs` does not pass `-lm` |
| Constants | Hexadecimal bits, such as `0x3FF8000000000000` | Decimal text, which LLVM rejects unless it is exact |

A 32-bit constant in LLVM text is still written as the bits of the equivalent
64-bit value. Parse the source text straight to 32 bits first, then widen, to
avoid rounding twice.

**Semantics to write down.** Overflow and division by zero give infinity or NaN
under IEEE rules, while the same integer operations stop the program. Say so in
the spec, because beginners will notice the difference.

**Conversions.** `fptosi` is undefined for NaN and out-of-range input. Check
before converting and trap with a line number, as integer division does. The
upper bound is `x < 9223372036854775808.0`. `i64::MAX` itself has no exact 64-bit
float, so comparing with `<=` against it lets a bad value through. Integers above
2^53 lose precision when converted to 64-bit floats.

**Printing.** Print the shortest text that reads back as the same value, and
keep a `.0` on whole numbers so that `1.0` does not look like an `int`. Choose
the spelling of NaN and infinity. Avoid `%f`, which hides small values.

**Built-ins.** `min` and `max` take integers only, and the built-in table has one
signature per name. Decide how a second type is selected before adding math
functions, and specify what `min` does with NaN.

**Tests.** Cover NaN, both infinities, negative zero, the smallest and largest
values, conversion limits and `0.1 + 0.2`. Run each in both build modes and
compare exact bits or printed text. Extend `benchmarks/differential.py` too.

## Nested structs and arrays

**Give assignment a general target.** `SetField` holds one variable and one
field. `game.player.health = 5` and `scores[i] = 5` both need a path. One
"place" type shared by assignment, field reads and `mut` arguments is easier to
extend than a new statement kind for each shape.

**Evaluate a compound target once.** `x += 1` is expanded to `x = x + 1`, which
is safe while targets are plain names. With `scores[next()] += 1` that would call
`next()` twice. Compute the address once, then load and store through it.

**Reject infinite types.** Once fields can be structs, `struct A { b: B }` with
`struct B { a: A }` has no finite size. Detect the cycle in the checker and
name each field along it.

**Check every index.** Trap with the line, the index and the length. LLVM can
remove checks it proves unnecessary in a counted loop, so measure before
offering an unchecked form.

**Watch copy costs.** Struct values are passed and returned as whole LLVM
aggregates. That suits a small `Player`, not a 10,000-element array. The design
rule asks for expensive copies to be visible. Passing large read-only
parameters by pointer keeps value semantics without the copy, provided that
nothing can change the original during the call.

**Keep borrows whole at first.** `mut` is exclusive over the entire variable.
Keep that rule when `mut game.player` or `mut scores[i]` arrives. Two different
indices cannot generally be proved different at compile time, and the backend
marks these pointers `noalias`, so a missed overlap is undefined behavior.

## Strings and owned memory

A `str` is a pointer to NUL-terminated static data, compared with `strcmp`. That
is fine for literals. Joining, slicing or reading text needs a length, and
adding one changes struct layouts, printing, equality and the C boundary. Decide
the representation before arrays and C calls start to depend on the current one.

Nothing in Scythe allocates today. The first value that does needs an owner, a
point where it is released and a rule for `let b = a`. The roadmap puts vectors
and maps in 0.0.3 and ownership in 0.0.4. Settle the ownership rule on paper
before the first growable type, even if the full checker comes later.

## Modules

- `Span` is a byte range with no file. Diagnostics, Reaper edits, trap lines
  and query output all assume one source. Add a file identity before imports.
- Reaper replaces one file atomically. A repair across files can stop halfway,
  so keep repairs to a single file until there is a plan for that.
- Cache snapshots are stored per source path. A test must also depend on the
  imported functions and structs it reaches.

## Calling C

The roadmap lists native interoperability as longer-term work. These points
affect earlier decisions:

- `int` is 64-bit and C's `int` is usually 32-bit. Declarations need explicit
  C widths.
- Start with scalars and pointers. LLVM does not apply C's rules for passing
  structs by value, so doing it directly gives wrong results on some layouts.
- `native.rs` links a fixed set of inputs. Libraries need a declared place in
  the program or project.
- Treat every C function as impure in `cache.rs`. Reaper runs tests, so a repair
  would run that C code as well. Repeat the trusted-code warning there.
- A C call can break memory safety. Mark the boundary in the source.

## Benchmarks

The method in [benchmarks/README.md](../benchmarks/README.md) is sound. Some
cautions for reading results:

- In the `19c70d0` results, primes took 97.46 ms against 98.94 ms. Treat a gap
  that small as a tie unless repeated runs show otherwise. Report the spread
  next to each median.
- Runs near 100 ms include process startup. Use inputs that run for a second or
  more when comparing generated code.
- Both compilers use the same Clang, so similar speed on integer loops is the
  expected result. Copies, allocation and bounds checks are where the languages
  will differ.
- Record results with the commit and machine in the repository, including the
  losses.

## Questions for the owner

These are product choices. Work that does not depend on them can continue.
Record each answer in the roadmap or the language spec.

1. **Float names.** Suggestion: `float` for 64-bit, to sit beside `int`, and `f32`
   for graphics and AI data. The alternative is `f64` and `f32`.
2. **When to add C calls.** Suggestion: a small version soon after arrays, since
   opening a window or using a GPU depends on it. The roadmap order stands
   until the owner decides.
3. **Automated checks.** Suggestion: run the existing format, Clippy and test
   commands on GitHub for each push to `dev`. Nothing outside a session
   verifies the branch today.
