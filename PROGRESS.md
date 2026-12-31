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
4. Continue in [roadmap order](ROADMAP.md).
   The first 0.0.2 tools are in place. For 0.0.3, read the nested structs
   and arrays section of [guidance](docs/guidance.md#nested-structs-and-arrays).
   Turn the [proposed tests](docs/guidance.md#first-acceptance-test-for-003)
   into compiler regression cases for reading a nested field and rejecting a
   recursive value layout. Plan single evaluation of assignment targets before adding
   writes. Record string and ownership decisions before growable types.

## Latest verification at `8f22ca7`

- Built and extracted both x64 archives in paths with spaces. Linux and
  Windows under Wine each built all 11 examples with `scythe build FILE`
  and `--release`, passed all 18 example tests with `test FILE --clean`
  in each mode, applied all five repairs to disposable copies with
  `repair FILE --apply` and reached KEEPER OF THE TIDE with `1 1 1`.
  Checked `explain E0302`, `fmt examples/jump.scy --check` and
  `lint examples/jump.scy` from the extracted tools. The updated portable
  Windows preview still needs a native run.
- With `SCYTHE_CLANG=/workspace/scratch/recheck/llvm/bin/clang` (23.1.8),
  compiled each of the 11 examples and five timed fixtures with `build
  FILE --release -o PATH` using both `6ce67f6` and `8f22ca7`. All 16 pairs
  matched byte for byte with `cmp`. The new CLI tools did not change those
  release binaries.
- Both Clang 19.1.7 and 23.1.8 passed `benchmarks/compare.py --verify-only`.
  With `--clang /workspace/scratch/recheck/llvm/bin/clang`, ran
  `python3 -B benchmarks/float_oracle.py --seed 15123` (46,224 outputs
  per mode) and `python3 -B benchmarks/differential.py --seed 2027` (5,265
  outputs per compiler and mode). All matched.
- For 0.0.3, confirmed the nested example and the recursive layout still
  give E0212. Checked the copy, move and recursive layout cases against
  Blood. The [design notes](docs/guidance.md#nested-structs-and-arrays)
  record the results. No new language semantics are enabled.

## 0.0.2 tool checks

- `scythe fmt` previews by default. `--check` reports differences and
  `--write` uses the same guarded file replacement as Reaper. The CLI
  verifies token and line break equivalence. `scythe lint` reports W0001
  for functions unreachable from main or any test. These commands and
  `explain` need no linker. The development version string remains
  `0.0.1-dev`. No release was published.
- Ran [the guide](docs/first-program.md) through the deliberate typo,
  covered repair, formatting, unused function warning and release build.
  The final program printed 6 and 10. The original Windows archive at
  `6ce67f6` does not include the new commands.
- `cargo fmt --all -- --check` and `cargo clippy --all-targets --locked
  --offline -- -D warnings` passed. `cargo test --locked --offline` and
  `cargo test --locked --offline --release` each passed 114 Linux tests.
  The [Windows cross-build commands](docs/windows.md#reproduce-from-the-original-cloud-host)
  passed 113 release tests under Wine 10. The Unix symlink test is
  platform-specific. Clippy passed with warnings denied for both targets.
- `python3 -B benchmarks/compare.py --verify-only --clang /workspace/scratch/recheck/llvm/bin/clang`
  with Clang 23.1.8 passed the paired checks below and both linters found
  only `unused_bonus` in the modified copy of Player.

### Explanations and Reaper

- `scythe explain E0302` and `--json` work offline for all 47 error codes.
  The embedded text comes from `docs/errors.md`. The fifth Reaper rule
  handles unique variable reads. Try `scythe repair examples/broken/variable.scy`.
  It refuses ambiguous spellings, writes, `mut` arguments and edits in tests.
  Uncovered expressions and failing tests block application.
- `cargo test --locked --offline` and its `--release` variant passed 109
  tests each on Linux. `python3 -B benchmarks/compare.py --verify-only`
  passed 10 tests, 20 rejections and 8 traps per compiler with Clang 19.1.7.
  Reaper restored and retested all five cases. Blood lint refused the
  misspelled variable during loading and fixed its redundant clone control.

## Native Windows x64

The owner tested the portable build from `6ce67f6` on native Windows x64.
All 11 examples built in both development and release modes. All 18 example
tests passed in each mode. Reaper repaired all four broken examples with
`--apply`. The RPG reached KEEPER OF THE TIDE. The Rust test suite was
not run on native Windows. See the [Windows guide](docs/windows.md) for
the separate source build and Wine checks.

## Player recheck

- [The Player study](benchmarks/PLAYER_UNROLL.md) now includes the owner's
  Ryzen 7 9800X3D result on Fedora WSL. With the same `40ce812` compiler
  and Blood 0.0.28 on the cloud Xeon, the generic Player loops compiled
  to one update each under Clang 19.1.7 and one for Scythe versus two for
  Blood under 23.1.8. The original finding below is specific to Clang 19.
- Verified `--long-player` using the documented command and `--verify-only`.
  The controls request two updates for Scythe and one for Blood. Inspect
  both back edges before interpreting the measurements.
- Ten trials per build at 1.5 billion frames on core 2 with Clang 23.1.8
  gave medians of 3598.79 ms for Scythe and 3139.92 ms for Blood. Two
  updates gave lower medians for both here, with substantial spread. Keep
  the defaults and repeat the four-way comparison on a quiet Ryzen before
  attributing the entire gap to unrolling.
  See the [raw controls](benchmarks/player_23_controls.json). This instance
  has the upstream driver in `/workspace/scratch/recheck/llvm/bin`.

## Paired release measurements

- Tested a clean checkout state at `6ce67f6` with
  `python3 benchmarks/compare.py --runs 6 --runtime-runs 24 --long-runs 6 --json`.
  All reference answers, test selections, expected failures and repair
  probes matched the recorded expectations. See [results and spread](benchmarks/RESULTS.md)
  and [raw samples](benchmarks/results-6ce67f6.json).
- Reran `python3 benchmarks/differential.py --seed N` with 2027, 0,
  8234 and 10107. Both compilers matched all 21,229 generated answers
  per mode, including repeated cases. Linux debug and release suites
  again passed 105 tests each. Clippy and formatting passed.
- Median fresh builds took 136–192 ms for Scythe and 2,871–3,317 ms
  for Blood. The compilers implement different amounts of checking.
  Scythe had the lower native median in three of five workloads at each
  input size. Player ran in 101.05 vs 100.01 ms and 948.30 vs 989.90 ms
  on the larger inputs. The difference changed direction. Retain the
  current struct layout. Physics took 15.5% and 8.6% longer, with Scythe
  first in only 4/24 and 1/6 pairs. Inspect the generated floating-point
  loop on a quiet machine before changing optimizations. The longer
  neuron run also took 5.9% longer, with three wins each.
- Run `python3 benchmarks/report.py benchmarks/results-6ce67f6.json` to
  recheck inputs and summaries. Use the same compiler build when reproducing
  the raw binary hashes. The results do not establish a universal winner.
- The Linux x64 archive contains all eleven prebuilt examples. Verified
  the extracted RPG ending, distance input, jump, both model tests and
  a covered field repair. Both archives passed `sha256sum --check SHA256SUMS.txt`
  in `/workspace/shared`. The Windows tests below used Wine 10 on Linux.
- Windows portable preview `6ce67f6` includes the compiler, examples, native
  demos and an x64 LLVM-MinGW subset. Extracted into a separate path with
  spaces, removed toolchain overrides, executed the RPG launcher, built and
  ran the jump, passed model tests and applied a covered field edit to a
  disposable copy. Previews are local workspace files, with no public release.

## Windows and Player performance

- The official Windows GNU Rust target, a local MinGW cross compiler, Wine 10
  and Windows LLVM-MinGW are present on this cloud instance. The default
  setup draft covers Linux. See [reproduction steps](docs/windows.md).
  The standalone compiler built all eleven examples in a path with spaces.
  The RPG reached KEEPER OF THE TIDE. The field repair preview was verified.
  Windows installations require the matching GNU-target Clang configuration
  files. Omitting those from a portable copy broke linker discovery.
- Linux `cargo test --offline --locked` and the `--release` run passed 105
  tests each. Clippy passed for both target triples. GNU Windows testing
  passed 104 release tests under Wine. The Unix symlink test is platform-specific.
  That cloud run used Wine. MSVC remains untested.
- The [Player investigation](benchmarks/PLAYER_UNROLL.md) found one update
  per pass in both compilers with Clang 19.1.7. Forcing two updates won 10/24 Player pairs
  and gave mixed results elsewhere. Preserve the current safety checks and
  LLVM defaults. The next performance question is why the game loop improved
  with forced unrolling while the physics loop slowed down.

## Float checkpoint after the guidance merge

- Merged `33c5a83` into `dev` in `bc43c94`. Reread the float guidance and
  updated it for the implemented behavior. The [error index](docs/errors.md)
  now has a permanent source and execution check in `tests/reference.rs`.
  Float decimal syntax adds five IDs. E0214 guards invalid float tokens
  inside the parser. The lexer usually diagnoses malformed source earlier.
- Implemented native `f32` and `float` (`f64`), scientific notation, math
  built-ins, decimal input, precise printing and guarded conversions.
  Kept round-trip output without forcing `.0` or claiming shortest output.
  This avoids a second formatting library. For example, `1.0` prints as `1`.
- `cargo test --locked --offline` passed 103 checks in each profile. Run `scythe run` on
  `examples/jump.scy`, `examples/learn.scy` and `examples/distance.scy`.
  The model predicted 6.99999905 for the held-out target 7.
- `python3 benchmarks/compare.py --verify-only` passed 10 tests and 19
  rejections per language with Blood 0.0.28, including actual invalid
  conversion probes. `python3 benchmarks/float_oracle.py --seed 15123`
  matched 46,224 results per build mode using a separate C11 oracle.
  A graph stress test originally used `f32` as a function name. Its helpers
  now use `link_` so they cannot shadow the built-in conversion.

## Guidance branch review

- Reviewed `docs/codex-guidance` at `33c5a83` against `dev` at `40ce812`.
  The eight changed files are Markdown. `cargo test --locked --offline`
  passed all 80 tests on the branch. A separate reference check matched all
  42 production diagnostic IDs. It exercised 41 via the CLI and E0306 by
  passing the checker a deliberately inconsistent tree. E0200 only appeared
  in a renderer unit test. All 84 tests passed with the four added reference
  checks, and Clippy passed with warnings denied.
- Built and ran 11 runtime failure cases in both modes. Verified entry
  statuses, empty tests, preview versus apply, the 16/17 edit boundary,
  parser depth and height, exact/oversized test output and a five-second
  timeout. The timeout belongs to the case (124). The suite exited 1 and
  proceeded to the next test. The compiler exposes no heap-owned values,
  but the compiler itself and buffered I/O can allocate.
- Clang 19 accepted `double 0.1` and rejected `float 0.1` in textual IR.
  A dynamic `frem` needed `-lm` on this host. Corrected the conversion,
  precision, NaN and literal notes. Removed the assumed speed tie based
  on a common driver, the proposed early C milestone and the suggestion to
  consider unchecked indexing. Shared tools cannot guarantee matching output
  cost. Interoperability already has a roadmap slot. Keep bounds checks
  unless the compiler proves them redundant. The milestone order is unchanged.
- The [native Windows check](#native-windows-x64) covers the portable build.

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
