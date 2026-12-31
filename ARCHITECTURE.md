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

## Performance and boundaries

Native integers and booleans lower to i64 and i1. Locals use function-entry
slots eligible for register promotion. Literal strings share immutable
storage. The language exposes no raw pointers, heap objects or foreign calls.
This small value model defers ownership analysis until there are actual owned
resources. Stack exhaustion from deep recursion remains possible.

The first version checks one complete file per invocation. It does not cache
test verdicts. [Blood research](docs/blood.md) explains how to separate
signature, body, ownership and test dependencies when incrementality arrives.
A fresh build must remain the reference for later cached work.

## Reaper verification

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
