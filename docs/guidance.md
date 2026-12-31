# Guidance for upcoming work

Use [ROADMAP.md](../ROADMAP.md) for priorities. The review began on `dev` at
`40ce812` with Clang 19 on Linux x86-64 and continued through the float
implementation. Future designs are proposals. When a test and the specification disagree, investigate
the cause and keep a regression case. A current implementation can itself
contain a bug.

- [Adding a type](#adding-a-type)
- [Floating point](#floating-point)
- [Nested structs and arrays](#nested-structs-and-arrays)
- [Strings and owned memory](#strings-and-owned-memory)
- [Modules](#modules)
- [Calling C](#calling-c)
- [Benchmarks](#benchmarks)
- [Open decisions](#open-decisions)

## Adding a type

Review the applicable entries for each type. An exhaustive Rust match can catch
a missing variant. It cannot detect an omitted cache dependency.

| Place | What to change |
| --- | --- |
| `src/ast.rs` | `Type`, its `Display` and `Type::label` |
| `src/lexer.rs`, `src/parser.rs` | Literal syntax, `type_name` and the "Expected a type" text |
| `src/check.rs` | Operator rules in `expr`, the help in `expect`, built-in signatures |
| `src/llvm.rs` | `IrType`, literals, `binary`, unary minus, `print` dispatch in `call` |
| `runtime/runtime.c` | Add typed I/O only for types with defined input or output semantics |
| `src/graph.rs`, `reject_aliases` | Walk every new expression form, or calls and aliases inside it go unseen |
| `src/cache.rs` | `pure` consults `is_pure_builtin` in `src/check.rs` |
| `src/llvm.rs` probes | A repair inside the new expression must still record a hit |

Two places need explicit tests.

- **Cache purity.** `pure` uses the effect flags in `BUILTINS`.
  The cache also checks every transitively reached function. Marking
  a deterministic function impure costs time. Marking a function that reads
  input, time or randomness pure can reuse a stale pass.
- **Reaper operands.** `plausible_number` is one of the parser guards for `=>`.
  A suitable expression boundary and successful rechecking also matter.
  Check the guard when adding literals of a new ordered type.

Finish with the language spec, the Scythe skill, [errors.md](errors.md), an
example that runs and a paired Blood case where one makes sense.

## Floating point

Scythe now uses `float` (also spelled `f64`) and `f32`. Read
[the numeric rules](../LANGUAGE_SPEC.md#floating-point) before changing
them. Source decimals require digits on each side of the point.
`0..10`, `0..=10`, `1..2` and `player.health` must keep their meanings.
Float endpoints in `for i in 1.0..2.0` and mixed `1 + 1.5` now give E0401.
Suggest a deliberate conversion, keeping `for` integer-only. Built-ins such
as `min` and `max` resolve to a single width at compile time.

### LLVM checks

| Operation | Implementation and reason |
| --- | --- |
| `-x` | `fneg` preserves the sign change on zero. Subtraction from positive zero loses it. |
| `!=` | `fcmp une` is true for an unordered pair. `fcmp one` is false for unordered operands, as is `fcmp oeq`. |
| `== < <= > >=` | Ordered predicates are false if either operand is NaN. |
| `+ - * /` | Use `fadd`, `fsub`, `fmul`, `fdiv` without fast-math flags. Reassociation or contraction can change results. |
| `%` | Use `frem`. A dynamic remainder with Clang 19 on Linux required `-lm` for `fmod`. `native.rs` links it on Linux. |
| Constants | Use exact hex bits. Clang 19 accepts `double 0.1` and `float 1.5` but rejects `float 0.1`. Decimal IR is parsed through binary64 and must narrow exactly for binary32. |

For a binary32 literal, parse the source directly to binary32, widen that
rounded value exactly and encode its binary64 bits. This avoids rounding the
source twice. LLVM accepts `0x3FF8000000000000` for 1.5 at either width.

Document IEEE behavior for infinities, NaN, signed zeros and subnormals. Checked
integer overflow and division by zero terminate the program. An invalid LLVM
`fptosi` produces poison. Check a floating value before conversion, reject NaN,
and require `-9223372036854775808.0 <= x` and `x < 9223372036854775808.0`.
Report the source line. Converting `i64::MAX` to binary64 rounds it to the
excluded upper limit. Beyond 2⁵³ some integers still have exact binary64
representations, but consecutive integers can round to the same value.

The runtime prints up to 9 or 17 significant digits, using `nan` for all
NaNs. The format preserves round trips and can print `1.0` as `1`. Fixed
six-place `%f` can turn small nonzero values into apparent zeros. Test both
build modes against independent answers for `0.1 + 0.2`, extremes, signed zero, NaN,
infinities and conversion boundaries. Compare bits for finite values and
classify NaNs without relying on a payload.

## Nested structs and arrays

### First acceptance test for 0.0.3

The following is a proposed test. At `8f22ca7` the first nested field
still triggers E0212. Start by checking the read with `remaining`, then
the compound write through `hit`. Keep coverage for the original value
after the update.

```scythe
struct Scene {
    player: Player
}

struct Player {
    health: int
}

fn remaining(scene: Scene) -> int {
    return scene.player.health
}

fn hit(mut scene: Scene) {
    scene.player.health -= 7
}

test "copies keep independent health" {
    let start = Scene { player: Player { health: 100 } }
    let current = start
    hit(mut current)
    assert remaining(current) == 93
    assert remaining(start) == 100
}
```

I checked the equivalent Blood 0.0.28 program. Use the `twins` package
from [the paired checks](../benchmarks/README.md), `namespace twins`,
`priv` on structs and functions, `i64` for `int` and an empty
`pub fn main() {}`. Blood rejects the later use of `start` after
`let current = start` moves it. With `let current = start.clone()`,
both `blood test` and `blood test --release --engine native` passed.
For Scythe, preserve the independent value behavior of existing flat
structs. Measure the cost separately from the semantics.

For the second test, keep just the two struct declarations, replace
`health: int` with `scene: Scene` and add `fn main() {}`. Blood rejects
the cycle because it would require an infinitely large value.
Scythe currently rejects both programs at the first nested field.
Once valid nesting works, detect cycles in `Types::new` before LLVM
emission. Check forward references, self-cycles, indirect cycles and
diamonds with a shared leaf. A long acyclic chain should not exhaust
the checker stack. Compute sizes with checked arithmetic since repeated
pairs of the previous type can double the layout at each level.

### Evaluation and borrowing

**Plan for nested targets.** `SetField` holds one variable and one field.
`game.player.health = 5` and `scores[i] = 5` both need a path. Consider sharing
a typed target representation across reads, writes and `mut` arguments once
those paths are supported.

**Evaluate a compound target once.** `x += 1` is expanded to `x = x + 1`, which
is safe for simple names and single fields of local variables. With
`scores[next()] += 1` that would call `next()` twice. Compute the address once,
then load and store through it.

**Reject infinite types.** Once fields can be structs, `struct A { b: B }` with
`struct B { a: A }` has no finite size. Detect the cycle in the checker and name
each field along it.

**Check every index.** Trap with the line, the index and the length. Keep bounds
checks in safe code. Inspect optimized IR and measure whether LLVM removes
checks that it can prove redundant.

**Watch copy costs.** Ordinary struct arguments and results are LLVM aggregates.
A `mut` argument is a pointer. Inspect the optimized calling convention before
assuming an aggregate implies a physical copy. Passing large read-only
parameters by pointer keeps value semantics without the copy, provided the
source cannot change from argument evaluation through the end of the call. A
later argument with side effects can invalidate an early read.

**Keep borrows whole at first.** `mut` is exclusive over the entire variable.
Keep that rule when `mut game.player` or `mut scores[i]` arrives. Two different
indices cannot generally be proved different at compile time, and the backend
marks these pointers `noalias`, so an overlapping access that violates the LLVM
alias contract can cause undefined behavior.

## Strings and owned memory

A `str` is a pointer to NUL-terminated static data, compared with `strcmp`. That
is fine for literals. A pointer and length could support slices without copying.
A representation change affects layouts, printing, equality and the C boundary.
Decide the representation before arrays and C calls start to depend on the
current one.

The current language exposes no heap-owned value. The compiler and host
libraries, including buffered I/O, can allocate. The first value with dynamic
storage needs an owner, a point where it is released and a rule for `let b = a`.
The roadmap puts vectors and maps in 0.0.3 and ownership in 0.0.4. Settle the
ownership rule on paper before the first growable type, even if the full checker
comes later.

## Modules

- `Span` is a byte range with no file. Diagnostics, Reaper edits, trap lines
  and query output all assume one source. Add a file identity before imports.
- Reaper stages one file in the same directory and uses a rename. Its final
  content check does not lock out concurrent writers. A repair across files can stop halfway,
  so keep repairs to a single file until there is a plan for that.
- Cache snapshots are stored per source path. A test must also depend on the
  imported functions and structs it reaches.

## Calling C

The roadmap lists native interoperability as longer-term work. These points can
inform earlier decisions.

- `int` is 64-bit and C's `int` is usually 32-bit. Declarations need explicit
  C widths.
- Begin with explicitly sized scalars. Keep raw pointers behind a checked
  boundary. Match the target C ABI before passing aggregates. Clang 19 on
  this Linux host lowers a pair of C `int` fields to a single `i64` argument.
- `native.rs` links a fixed set of inputs. Libraries need a declared place in
  the program or project.
- Treat foreign functions as impure by default. Reaper runs tests that can
  reach foreign code, even during a preview. Repeat the trusted-code warning there.
- A C call can break memory safety. Mark the boundary in the source.

## Benchmarks

Use [the paired methodology](../benchmarks/README.md) and check outputs before
timing. Record commits, machines, flags, cache state, medians, spread and
losses. The 24 prime runs at `19c70d0` had medians of 97.46 ms for Scythe and
98.94 ms for Blood. Observed ranges were 84.12–207.51 ms and 84.79–126.39 ms.
That overlap warrants repeating the experiment.

A process launch, input and output are part of each sample. Vary input size and
include longer runs to distinguish startup from kernel cost. A shared Clang
driver cannot establish equal performance. Inspect generated code, runtime
calls, checks, copies and memory use before explaining a difference.

## Open decisions

- Keep native interoperability at its roadmap position. A window or GPU
  backend could use a library or a runtime binding. Neither choice requires
  exposing arbitrary C calls early.
- The repository has no tracked CI workflow at this checkpoint. Remote
  settings are independent. Use the checks in [AGENTS.md](../AGENTS.md)
  and discuss hosted checks separately before enabling them.
