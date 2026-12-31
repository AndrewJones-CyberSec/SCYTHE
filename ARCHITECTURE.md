# ScytheC architecture

The first compiler is a Rust crate with a small CLI. The checker annotates
the parsed tree with types and function-local binding IDs. The resulting
typed tree is the intermediate representation. Spans are half-open UTF-8
byte ranges into one input file. Line and column numbers start at one.

1. The lexer and recursive descent parser construct the tree. A Pratt parser
   handles precedence. Syntax errors stop before code generation.
2. A signature pass makes forward calls and recursion possible. A checking
   pass resolves locals, checks calls, operator types and control flow, and
   assigns concrete types. A separate entry check only runs for executables.
3. The backend writes LLVM text directly. Clang optimizes and links it with
   small C runtime objects compiled once by Cargo and embedded in the driver.
   LLVM is available in the development environment, so no C transpilation
   fallback is needed. A system linker and Clang remain host prerequisites.
4. A separate test entry selects one test per process. Runtime traps in one
   test cannot terminate the driver or prevent later tests from running.
5. Source diagnostics supply precise edits to Reaper. Corrections must be
   validated in isolation before an explicit write. See [ROADMAP.md](ROADMAP.md).

## Native hosts

The Cargo build script embeds runtime objects for its target. Linux uses
ELF. Windows x64 uses COFF and writes a PE executable with an explicit
`.exe` suffix. The portable Windows build looks for LLVM-MinGW relative
to its own executable. `SCYTHE_CLANG` overrides discovery. The Windows
runtime preserves LF in redirected output and seeds game randomness from
a high-resolution counter and process identity. On both platforms Reaper
checks the hard-link count before replacing a file. The Windows check uses
a single call to the OS on a live file handle. See [Windows](docs/windows.md).

## Performance and boundaries

Native integers and booleans lower to i64 and i1. Locals use function-entry
slots eligible for register promotion. Literal strings share immutable
storage. The language exposes no raw pointers, heap objects or foreign calls.
This small value model defers ownership analysis until there are actual owned
resources. Stack exhaustion from deep recursion remains possible.

The first version checks one complete file per invocation and caches eligible
test passes. [Blood research](docs/blood.md) explains how to separate
signature, body, ownership and test dependencies when incrementality arrives.
A fresh build must remain the reference for later cached work.

### Floating-point lowering

The checker chooses widths and overloaded built-ins statically. Literal
parsing rounds directly to the chosen width. The backend emits exact LLVM
hexadecimal constants, `float` for Scythe `f32` and `double` for `float`.
Arithmetic has no fast-math or contraction flags. Comparisons distinguish
ordered and unordered cases. The min and max intrinsics handle NaN. A
bitwise tie rule preserves signed zeros in either argument order.
The compiler branches to a runtime diagnostic for non-finite or out-of-range
float-to-int input before LLVM `fptosi`, which would otherwise produce poison.
Remainder can lower to a host math library call. Tests that read floating
input always run. Deterministic numeric built-ins can reuse passing results.

### Value layouts and calls

Struct fields have declaration-order indices, checked once and stored on the
typed tree. LLVM named aggregates use `insertvalue` and `extractvalue`.
Ordinary values can stay in registers. A `mut` argument passes the address of
an existing slot. The checker enforces exclusive access to the whole binding
across that call, allowing the backend to mark these pointers `noalias`. No
reference can escape. This deliberately excludes sharing even a read of
the variable in a sibling argument. The cache includes all struct declarations
to invalidate changes to layouts, even for an unrelated type.

## Reaper verification

For a misspelled variable read, only a failed lookup searches the active
scopes for a single spelling correction. The spelling and candidate must each
have at least three characters. Shadowed matches are ambiguous. Never
redirect writes or `mut` arguments. A successful lookup takes its usual path.
The CLI embeds the diagnostic table from `docs/errors.md` for offline
`scythe explain` queries. No advice or suggestions enter compiled programs.

The first diagnostic with a precise correction starts a new in-memory
candidate. Reaper maps offsets through previous changes, checks UTF-8
boundaries and rejects overlaps, changes in tests or more than 16 edits.
Reanalysis after each step catches type errors before any file is written.

The compiler emits functions reachable from the selected entry, retaining
full source checking for unreachable code. Reaper builds the normal program
when a main exists and separately emits a test executable with a probe for
each replacement span. Each probe marks evaluation of the smallest enclosing
expression. A branch skipped at runtime or a short-circuited operand cannot
supply evidence for a change inside it. The coverage driver sends the result
to the parent after each successful test. Normal executables contain no probes.

Applying requires passing all tests and exercising every edit. A temporary
file in the source directory preserves permissions. The driver checks that
the original bytes still match immediately before renaming. This guards
against stale edits during verification, but concurrent editors do not share
a lock. Do not save another change during repair. Symlinks, hard-linked
files and read-only inputs are refused for writes.

## Formatting and lint

The formatter parses first, then uses the lexer on each line to adjust
whitespace around tokens. It preserves comments and raw literal spelling.
The CLI compares the original and formatted token streams, including
newline boundaries, before accepting a change. Explicit writes share
the guarded replacement in `src/source.rs` with Reaper.

Lint uses the existing call graph. It takes `main` and every test as
roots, then reports W0001 in source order for functions outside the
reachable set. Conditional calls count even in constant branches. A
file without roots can be a collection of helpers, so lint skips the
rule. Neither command executes the user's program.

## Incremental test results

The graph records call sites and walks dependencies iteratively through
recursion. Each pure test has a BLAKE3 key covering its declaration and all
transitively called function declarations, including signatures and bodies.
It also includes the Scythe executable with its embedded runtime, optimization
mode, Clang driver file and relevant path settings. Inputs that use output,
randomness or stdin anywhere in the call graph always execute.

For each canonical source path and build mode the driver keeps one
checksummed list of successful keys under `$XDG_CACHE_HOME/scythe/tests-v1`
(otherwise `~/.cache/scythe/tests-v1` on Linux or
`%LOCALAPPDATA%\scythe\tests-v1` on Windows). Only missed tests enter code generation.
A corrupt or unavailable snapshot triggers fresh execution. This is trusted
local data. Use `scythe test FILE.scy --clean` after external toolchain changes,
especially changes behind a wrapper, OS libraries or resource limits.
A clean run refreshes the snapshot. Reaper always bypasses reuse.

This is test selection, not a full incremental compiler. Program builds
always compile from source. The checker still visits all definitions.
