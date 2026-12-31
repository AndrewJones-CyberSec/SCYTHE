---
name: scythe
description: Write, inspect, test and repair single-file Scythe programs with ScytheC and Reaper. Use for .scy code, Scythe diagnostics or the Scythe compiler.
---

# Scythe

Start with `scythe version` and `scythe --help`. In the source checkout
`cargo build --locked --release` produces `target/release/scythe`.
See [the language specification](../../LANGUAGE_SPEC.md) for the exact rules
and [the error reference](../../docs/errors.md) for diagnostic and exit codes.

## Write a small program

```scythe
fn award(score: int, bonus: int) -> int {
    return score + bonus
}

fn main() {
    let points = award(37, 5)
    print(points)
}

test "points include the bonus" {
    assert award(37, 5) == 42
}
```

Use `let` for initialized, statically typed locals. Use explicit parameter and
result types, braces and a newline between simple statements. Pass an integer
to `random` for an exclusive upper bound. Structs have scalar fields. Write
`mut` on both the parameter and its argument to change a caller's variable.
See [player.scy](../../examples/player.scy). `print` takes one value. Use `float` (`f64`) with decimal literals or `f32` with literals like `0.5f32`.
Use `float(count)` or `f32(count)` before mixing in integers. Truncating
`int(x)` stops on non-finite or out-of-range input. Use `is_finite(x)` for
computed results and a suitable tolerance in numeric tests. See
[jump.scy](../../examples/jump.scy) and [learn.scy](../../examples/learn.scy).
Avoid string concatenation, array syntax and imports in this version.

## Inspect and fix

1. Run `scythe check FILE.scy --json`. Address the first diagnostic, then
   recheck. Use `scythe explain E0302 --json` with the reported ID for
   the meaning and advice without opening a source file. Byte ranges are zero-based and end-exclusive. Human line and
   column numbers begin at one. Never use a byte offset as a character index.
2. Preview whitespace changes with `scythe fmt FILE.scy`. Use `--check`
   to check style or `--write` to save requested formatting. Use
   `scythe lint FILE.scy --json` to find functions unreachable from
   main or tests. Review W0001 before removing code.
3. On a clean check, use `map FILE.scy` to find symbols, `inspect FILE.scy NAME`
   for exact source and reaching tests, `callers FILE.scy NAME` for direct
   use sites and `dependencies FILE.scy NAME` for transitively called functions.
   Prefix each command with `scythe`. Use `--json` for machine consumption.
4. With trusted source, use `scythe repair FILE.scy --dry-run --json` on
   function spelling, variable or field reads, missing `)` or transposed comparisons.
   Review the changes. Check `verified` and the `exercised_by` list for every
   edit. A successful preview can contain an unverified suggestion.
5. Use `scythe repair FILE.scy --apply` only when authorized to modify source.
   It rechecks, builds and executes tests again. Preserve user changes. Never
   weaken tests or assertions to force an edit to pass. Fix ambiguous issues
   manually after establishing intent.
6. Run `scythe test FILE.scy --clean --json`. Inspect executed, cached,
   passed and failed counts. Exit 2 for an empty selection is not success.
   Reproduce a failure with the full input and command line.
7. Use `scythe run FILE.scy` for interactive development and
   `scythe build FILE.scy --release -o PATH` for timing a native executable.
   Run the binary with known input. Check stdout, stderr and exit code.
   Separate build time from execution time. Keep overflow checks enabled.

## Compiler changes

Follow [AGENTS.md](../../AGENTS.md). Check the affected layer and its tests.
Run Rust unit and integration tests, a clean Scythe test run and the relevant
example in development and release modes. Record a regression test for every
bug. Use [the paired harness](../../benchmarks/README.md) for comparisons.
