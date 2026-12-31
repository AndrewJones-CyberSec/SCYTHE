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
4. Next add the interactive examples, time the matched workloads against
   Blood and finish the remaining [release checks](ROADMAP.md).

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
