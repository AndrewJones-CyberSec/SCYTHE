# Scythe roadmap

Scythe aims to be a statically typed, memory-safe language for AI and game
development. ScytheC is the compiler, `scythe` the CLI, `.scy` the file extension,
Reaper the repair engine and Reap the package manager. The current state lives
in [PROGRESS.md](PROGRESS.md). Checked items below have been demonstrated in the working compiler.

## Design rule

**Make the source easy to read without making the program slower.** Put the
work of explaining types, errors and costs in the compiler and tools. Keep
native execution, predictable memory use, safety and fast edits as design
constraints. No mandatory garbage collector, AI service or network connection.

| Friendly feature | Performance requirement | How to check |
| --- | --- | --- |
| `let score = 42` | Infer a concrete integer at compile time | Compare generated operations with an explicit `int` |
| `for i in 0..n` | Use a counted loop without building a collection | Inspect optimized output and measure allocations |
| `print(score)` | Resolve the typed output routine statically | Check for hidden boxing and dynamic dispatch |
| Simple function calls | Keep borrowing cheap and make expensive copies visible | Compare copy counts and inspect generated calls |
| Helpful errors and Reaper | Keep repair work outside the running program | Check the release binary and time clean and incremental checks |

When convenience adds measurable overhead, redesign it or expose the cost
explicitly. Preserve safety checks unless the compiler proves them redundant.
Specify integer widths, overflow, division, evaluation order and string
semantics before relying on backend defaults. Reject unsupported constructs
with useful errors. Use explicit optional and result types as the language grows.

## First playable checkpoint

Aim for an editable demo in the first hour of implementation. Time estimates
guide the order of work. Acceptance depends on running the programs.

1. Establish a Rust build, document the initial grammar in LANGUAGE_SPEC.md
   and record backend decisions in ARCHITECTURE.md. Start with a native Hello
   World test, including a change to the string that changes the output.
2. Parse source with byte spans, a recursive descent parser and Pratt
   expression parsing. Resolve names and check types before code generation.
   Use a small typed intermediate representation. Prefer LLVM. If unavailable,
   emit C through a separate backend and invoke the installed C compiler.
3. Make `scythe check`, `scythe build` and `scythe run` work on real .scy files.
   Checking should require no native linking. Building must produce a standalone
   executable. Running should preserve output and exit status.
4. Let the user change the numbers below, run the program, deliberately misspell
   `print` as `pritn`, then preview a Reaper correction. Verify that the original
   program prints 75 and that changing 25 to 40 makes it print 60.

```scythe
fn remaining(health: int, damage: int) -> int {
    return health - damage
}

fn main() {
    let health = 100
    print(remaining(health, 25))
}
```

Use the next work period to complete the release checks, improve diagnostics,
test the repairs and take the first measurements. Prioritize a reliable
edit, compile, run and repair cycle over adding commands.

## 0.0.1-dev release checks

- [x] Demonstrate variables, integer arithmetic, functions, returns, conditions,
      loops, strings, booleans and static type errors with executable tests.
- [x] Produce readable diagnostics and JSON from one representation. Include
      stable IDs, file, line, column, exact span, category, expected and actual
      values where known, cause, suggested edits, related definitions and
      verification commands where applicable.
- [x] Run built-in `test` blocks with `assert`. Check successes, failures and
      empty selection separately. Add compiler unit and end-to-end tests.
- [x] Demonstrate three deterministic Reaper corrections and refusal cases.
- [x] Build and run Hello World, calculator, Fibonacci, primes, a guessing
      game and a text RPG. Add input and any required language features for
      interactive examples. Include broken examples with expected diagnostics.
- [x] Document installation, examples, limitations, measurements and actual
      test results. Expand AGENTS.md and write `skills/scythe/SKILL.md`
      against the real CLI. Compare verified behavior with [Blood](docs/blood.md).

## Next priority for AI and games

- [x] Implement flat structs, named fields, value copies, explicit `mut`
      parameters and checks for exclusive use. Run the original Player demo.
- [x] Support native 32-bit and 64-bit floating point. Check literals,
      conversions, IEEE behavior, game movement and an AI calculation.
      See [floating point guidance](docs/guidance.md#floating-point).
- [x] Compare matching work against Blood and retain [raw measurements](benchmarks/results-6ce67f6.json).

## Design notes from the documentation review

These are proposals. They do not change the priority above or the milestone
order below.
The reasoning is in [docs/guidance.md](docs/guidance.md).

- [x] Add an [error, exit code and limit reference](docs/errors.md).
- [x] Complete the grammar for struct fields, struct values and field access.
- [x] Check that every production diagnostic code in `src/` appears in
      `docs/errors.md`. Exercise the reference against the compiler.
- [x] With floats, add the conversion, NaN, negative zero and printing cases
      listed in the guidance to both build modes.
- [ ] For nested fields and arrays, evaluate assignment targets once. Consider
      a shared representation for reads, writes and mutable arguments.
- [ ] Before growable values in 0.0.3, write down the string representation and
      the ownership rule that 0.0.4 will enforce.
- [ ] Before modules, add a file identity to spans, diagnostics and cache keys.
- [ ] Report the line for failed `read_int` and `random` calls, and investigate
      portable diagnostics for stack exhaustion.
- [ ] Let a program choose the seed for `random`, so game tests and replays can
      repeat a run. Calls without a seed can stay as they are.
- [x] Report the spread beside each benchmark median and add longer runs.

See [open decisions](docs/guidance.md#open-decisions) for additional context.

## Reaper acceptance criteria

Five rules work offline. They correct unique spelling mistakes in function
calls, field reads and variable reads, close an unambiguous missing
parenthesis and replace a transposed comparison operator such as `=>`. Decline
ambiguous matches. Never rewrite text inside comments or string literals for these rules.

1. Use compiler diagnostics and resolved definitions to propose precise edits.
   Preview the diff by default. Keep ordinary check, build and run read-only
   with respect to source.
2. Reject invalid spans, overlapping edits and stale input. Apply candidates to
   an isolated copy. Recheck, recompile and run the relevant tests. Until
   dependency tracking is trustworthy, run the full available suite.
3. Show what passed and what could not be verified. A successful compile alone
   cannot establish intent. Keep unverified candidates as suggestions.
4. Write changes only when explicitly requested and verification passes.
   Leave originals intact on failure. Test rollback, ambiguity, stale edits,
   repeat application and a candidate that compiles but breaks a test.
   Never hide diagnostics, weaken safety, edit expected results or remove tests.

## 0.0.2 tool checks

- [x] Explain every documented source error offline, including JSON output.
- [x] Verify unique variable read repairs and refuse uncertain edits.
- [x] Preview, check and save whitespace formatting. Preserve source tokens,
      line endings and comments. Test repeat formatting and linked files.
- [x] Warn about unreachable functions through the call graph, including cycles.
- [x] Run the [beginner guide](docs/first-program.md) from source to a release build.

## Measuring progress

Record the commit, machine, tool versions, flags, inputs, repeated samples and
median. Compare equivalent work on the same host with matching safety settings
and verified outputs. Alternate baseline and candidate runs. Investigate
regressions before accepting a convenience feature.

- **Clean build** measures source through native linking without cached artifacts.
- **Edit latency** measures checking and testing after an unchanged run, a
  comment edit, a function body edit and a signature change. Report tests
  executed, reused and skipped. Compare each outcome with a clean run.
- **Runtime** measures the compiled program separately. Use varying inputs
  and observable results, starting with prime counting and a game update loop.
  Track allocations, copies and peak memory as instrumentation becomes available.

## Later milestones

These are sequencing proposals. Design ownership and dependency tracking early
so later work can reuse the compiler's type and definition information.

| Target | Work |
| --- | --- |
| 0.0.2 | Extend Reaper, error explanations, formatting, linting and beginner guides |
| 0.0.3 | Nested structures, arrays, vectors, maps, modules, richer strings and pattern matching |
| 0.0.4 | Ownership and borrowing checks, explicit mutation and moves, safe resource handling |
| 0.0.5 | Track definitions, callers, types, settings, artifacts and test dependencies. Prove cached and clean results agree |
| 0.0.6 | Optimize LLVM release output, profile bottlenecks and evaluate a fast development backend |
| 0.0.7 | Reap, reproducible dependency resolution and offline builds |
| 0.0.8 | Language server, editor integrations and navigation |
| 0.0.9 | Agent queries for definitions, callers and context. Optional provider-independent assisted repairs |
| 0.1.0 | Experimental release candidate with verified installation, portability, examples and published limitations subject to owner approval |

Longer term, explore generics, traits, contracts, property tests, deterministic
fuzzing with shrinking and replay, model checking, simulated dependencies,
structured concurrency, compile-time generation, native interoperability,
WebAssembly and self-hosting.
