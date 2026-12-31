# Scythe development handoff

**Stage** — Native compiler running. The owner authorized implementation
and verified pushes to `dev` only. Never merge into `main` without approval.

## Resume here

1. Check `git status -sb` and `git log -5 --oneline --decorate`. On a fresh
   checkout, fetch `origin dev` and switch to `dev`. Preserve local changes.
2. On the original cloud instance run `. /workspace/.scythe-tools/env` to
   activate Rust 1.85.1 and Clang 19.1.7. Otherwise see [README](README.md).
3. Run `cargo test --locked`, then `cargo build --release --locked`. Use
   `target/release/scythe run examples/player_health.scy`.
4. Next implement the Reaper verification and preview flow, exercise
   interactive examples, and finish the [release checks](ROADMAP.md).
   Compare with Blood using matched inputs, not anecdotal speed claims.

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
