# Scythe development handoff

**Stage** — Native compiler and Reaper running. The owner authorized implementation
and verified pushes to `dev` only. Never merge into `main` without approval.

## Resume here

1. Check `git status -sb` and `git log -5 --oneline --decorate`. On a fresh
   checkout, fetch `origin dev` and switch to `dev`. Preserve local changes.
2. On the original cloud instance run `. /workspace/.scythe-tools/env` to
   activate Rust 1.85.1 and Clang 19.1.7. Otherwise see [README](README.md).
3. Run `cargo test --locked`, then `cargo build --release --locked`. Use
   `target/release/scythe run examples/player_health.scy`.
4. Next add native floats, test the numeric edge cases and time the
   expanded [paired workloads](benchmarks/README.md) against Blood.

## Documentation review, awaiting a check

- Branch `docs/codex-guidance`, based on `40ce812`, adds [guidance](docs/guidance.md)
  and an [error reference](docs/errors.md). It also completes the grammar and
  adds suggestions to the [roadmap](ROADMAP.md). It changes no source code.
- Written from reading the code. Nothing was built or run. Check the new claims
  against the compiler, then replace this section with the outcome.

## Player checkpoint

- The original [Player program](examples/player.scy) prints 75. Its two tests
  pass. Flat structs, explicit `mut` arguments, field reads and writes, and
  struct queries work. Reaper now verifies unique field read corrections.
- `cargo test --locked --offline` and its `--release` variant passed 80 tests
  each. Formatting and Clippy with warnings denied passed. The paired checks
  passed eight tests and rejected twelve invalid programs per compiler.
- At commit `19c70d0`, six alternating builds and 24 executions per language
  gave median runtimes of 97.46 ms for Scythe vs 98.94 ms for Blood on primes
  and 121.79 vs 134.35 ms on the integer game loop. Rerun after extending
  the suite. These small samples include startup and can vary by host load.

## Playable examples

- `cargo test --locked --offline` passed 64 tests. The example integration
  suite checks all eight Tide Bell paths, the guessing game's two exits,
  arithmetic menus and known Fibonacci and prime sequences. All seven
  example programs built with `scythe build FILE --release`. The six with
  tests passed all nine named tests using `scythe test FILE --clean`.
- [Agent instructions](skills/scythe/SKILL.md) and beginner examples are
  available. Use `scythe run examples/rpg.scy` for a playable demonstration.
- The first generated comparison used seeds 2027, 0, 8234 and 10107.
  The Reaper checkpoint and Blood each matched 21,229 answers per build
  mode, counting repeated boundary cases across seeds.

## Incremental tests and navigation

- `cargo test --locked --offline` passed 60 tests. Formatting and Clippy
  with warnings denied passed. Cache tests cover transitive edits, failures,
  new effects, corrupted records, cold parity and Reaper bypass.
- `scythe map`, `inspect`, `callers` and `dependencies` work without linking.
- `python3 benchmarks/compare.py --verify-only --blood /workspace/.scythe-tools/blood/blood`
  ran both real compilers. See [the comparison](docs/blood.md).

## Reaper and reachability checkpoint

- `cargo test --locked --offline` passed 49 tests (30 library, 4 CLI, 5
  LLVM, 2 native, 8 Reaper). `cargo clippy --locked --offline --all-targets
  -- -D warnings` and the release build passed.
- On disposable copies of all three [broken examples](examples/broken),
  `scythe repair FILE --apply`, `scythe run FILE --release` and
  `scythe test FILE --release` succeeded. Outputs were true, 42 and 75.
  No edits to tests are permitted. Only passing tests that execute the
  edited expressions can authorize a write. Verification always runs fresh.
- The compiler checks the entire file and emits reachable definitions only.
  Line locations count Unicode scalars and handle CR, LF and CRLF.

## Native compiler checkpoint

- Rust front end, typed syntax tree, checked i64 arithmetic, direct LLVM
  emission, embedded host runtime and CLI for check, build, run and test.
  No package system or general-purpose ownership checker yet.
- `cargo test --locked --offline` on the staged source passed 29 tests
  (22 library, 5 LLVM integration and 2 CLI integration). No cached verdicts.
- `cargo build --release --locked --offline` succeeded. Native smoke checks
  printed Hello, World! and player health 75. The CLI integration test
  changed damage to 40 and verified health 60. The player test passed in
  human and JSON modes. A helper for protected test spans awaits Reaper.
- [Blood source study](docs/blood.md) pinned at ff0495d. Official Blood
  0.0.28 available locally for comparison. No performance conclusions yet.
- The original white SCYTHE wordmark is not tracked in the checkout.
