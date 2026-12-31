# Compare Scythe with Blood

[See all paired medians and spreads](RESULTS.md) or inspect the
[raw samples from `6ce67f6`](results-6ce67f6.json). Recompute the tables
and check that the reference answers, medians and ranges still match with
`python3 benchmarks/report.py benchmarks/results-6ce67f6.json`. The report
uses Python's exclusive quartile calculation.

Run these checks on a quiet Linux host with Python 3.11+, Git, a release build
of Scythe, Clang 16+ and [Blood 0.0.28](https://github.com/anomalyco/blood/releases/tag/v0.0.28).
Verify the Blood archive against the release's SHA256SUMS.txt before extracting.
Keep its `std-store` next to the `blood` executable. The harness uses no Python
packages and installs nothing.

```sh
cargo build --release --locked
python3 benchmarks/compare.py --verify-only
python3 benchmarks/compare.py --runs 6
python3 benchmarks/compare.py --runs 6 --runtime-runs 24 --long-runs 6 --json > /tmp/scythe-vs-blood.json
```

Use `--blood PATH`, `--clang PATH` or `--scythe PATH` to select tools. The default
Scythe executable is `target/release/scythe`. Each run uses disposable copies of
the fixtures and local caches. Avoid changing compiler binaries or sources during
a run. The JSON report includes the Git revision and dirty flag, tool versions,
binary hashes, host CPU, inputs, expected answers, test counts and raw samples.

## Correctness first

- The paired kernels and test blocks must match after accounting for Blood's
  namespace, visibility, `i64` spelling and standard math function names.
  Each language supplies its own entry point to read one number and write
  one answer.
- `primes` counts primes through a limit using trial division. An independent
  Python sieve checks each result.
- `game` updates a bouncing character's position and score. A separate check
  sums the closed-form positions over the 512-frame horizontal cycle and
  47-frame jump. This measures integer game logic without graphics or input
  handling in the inner loop.
- `player` passes two flat `Player` values to `hit(mut player, mut rival, 7)`.
  The function updates health and score and calls a read-only health helper.
  Each hit awards points equal to the health missing after the hit. Health
  reaches zero after 15 hits and resets before the next one. The Python
  check sums 835 points per complete life and a triangular sum for the rest.
  The low three decimal digits of the answer carry remaining health. After
  50 million frames the expected score is 2,783,333,160 and health is 65.
  The test also checks out-of-order named fields, player names, a hit for
  25 starting from 100 and a hit that exceeds the remaining health.
  Both compilers must reject a missing `mut`, the same player passed twice
  as `mut`, a write through a read-only parameter, and unknown, mistyped,
  missing or duplicate fields. Separate copies contain `player.healht`
  and `palyer.health`. For each, Reaper must restore `player.health` and show
  that the test reached the edited expression. Check how Blood 0.0.28
  handles the same two typos. The archived `6ce67f6` report predates the
  variable spelling rule and only checks the field typo.
  A separate probe adds one unused helper. `scythe lint` and `blood lint
  --dead` must identify just `unused_bonus` without editing the file.
  `scythe fmt --check` must accept the example. Blood 0.0.28 does not
  implement `fmt`.
- `physics` steps a bouncing projectile in double precision (`f64`).
  The vertical speed starts at 6 and drops by 0.125 each frame. The
  projectile lands every 95 frames. The reference adds `t * (95 - t) / 2`
  over that cycle to compute eight times the sum of the heights. All
  intermediate heights are exact binary fractions. The expected output
  after 50 million frames is 37,600,007,250.
- `neuron` classifies 30 million inputs using two single-precision (`f32`)
  ReLU units and a weighted threshold. A Python reference enumerates the
  256 distinct inputs, rounding each multiply and addition to binary32
  with `struct`. There are 129 positives per cycle and 15,117,183 total.
  This measures scalar inference with fixed weights.
- Both floating-point fixtures run their tests in development and release
  modes. They check precision, remainder, square root, signed zero, NaNs,
  infinities, and minimum and maximum behavior. Separate malformed copies
  check mixed types, overflowing literals and a numeric condition. Untimed
  release probes verify that both languages truncate valid conversions to
  signed integers toward zero. For NaN, infinity or an out-of-range value,
  Scythe raises a runtime error. Blood's `.to_i64()` returns zero for NaN
  and clamps the other inputs to an integer bound. The JSON report records
  each outcome in `verified.physics` under the language's `conversions`.
- `parity` exercises recursive Fibonacci, empty and inclusive ranges, loop
  control, short-circuiting, signed division and remainder, and UTF-8 equality.
  The harness deliberately triggers signed overflow for addition, subtraction,
  multiplication and negation, division and remainder by zero, and the minimum
  integer divided or reduced modulo −1 in release builds.
  Both tools must reject malformed code and type errors, detect a failed
  assertion and distinguish an empty test selection. Changing the base case
  of a recursive helper must invalidate its caller's previously passing test.
- In copies of `parity`, the harness injects a misspelled function, missing
  parenthesis and transposed comparison. It tries `scythe repair --apply` and
  `blood lint --fix`, checking for exact source restoration and rerunning the
  five tests after successful edits. Reaper must identify the expected test
  that exercised each changed expression. A load refusal from Blood is reported
  separately. Blood's lint fixes target already checked code. A Blood-only
  control must remove a redundant `i64.clone()` and pass the tests. Scythe
  has no corresponding clone operation. These checks compare tool behavior
  on specific inputs without assuming the tools have the same purpose.
  Reaper must also leave a type mismatch and the ambiguous `fib(n - 2`
  untouched. The latter could mean either `fib(n) - 2` or `fib(n - 2)`.

## Reading the table

Each row shows a wall-clock median in milliseconds and the range of samples. Use `--runtime-runs` to collect
more execution samples without extra cold builds. Add `--long-runs 6` for a second series at ten
times the base input size, with alternating order and fresh reference checks. Order alternates between
Scythe first and Blood first. Every compiler command starts a new process.
Source staging, cleanup and Python reference calculations stay outside the
timer. Any unexpected status, missing test or wrong answer aborts the run.

| Metric | Work included |
| --- | --- |
| `build` | Fresh project and cache through native linking. Scythe uses `build main.scy --release -o app`. Blood uses `build --opt 3 --offline --release -o app` with `BLOOD_CPU=generic`. Both use the same Clang and checked signed 64-bit arithmetic. Every output binary is exercised. |
| `first_test` | First `test --json` after the fresh build. Each tool must execute the one available test. |
| `check` | Checking an unchanged file in an already verified project |
| `edit_check` | Checking after a different one-line arithmetic edit to the result each round. The original is restored and checked again outside the timer. |
| `warm_test` | Default test workflow on restored source with JSON reporting. The harness reports actual cache hits and executions. |
| `runtime` | Executing each previously compiled release binary on the same input. Includes process launch, numeric input, calculation and one line of output. |

The optional `long_runtime` metric covers the same execution steps as
`runtime`. The JSON includes both input series, ranges and raw nanoseconds.

Cold project builds still use the installed toolchains, Scythe's embedded
runtime objects, Blood's bundled standard library store and OS file caches.
Scythe checks the whole single file. Blood maintains a persistent project
store and checks ownership. Their CLI times include those differences.
These small fixtures cannot establish large-project incremental performance
or a general language ranking. Look at run-to-run variation and repeat close
results before interpreting a difference.

## Generated behavior checks

```sh
python3 benchmarks/differential.py --seed 2027
python3 benchmarks/differential.py --seed 2027 --emit scythe
```

The differential runner generates shared function bodies and independent
expected results. Both compilers check the sources, build in development and
release modes and evaluate the expressions on thirteen inputs. A mismatch
reports the expression, runtime input, expected result and actual output.
Use `--emit blood` or `--emit scythe` to reproduce the source. The seeds
used in the first review were 2027, 0, 8234 and 10107.

## Floating-point oracle

Run `python3 benchmarks/float_oracle.py --seed 15123` on Linux. This is an
additional correctness check against a C11 implementation compiled with
contraction and fast math disabled. It tests 18 operations at each of two
widths over 1,284 input pairs in both profiles. Compare finite results at
the bit level, including negative zero, and require canonical `nan` output
for NaN. Use `--emit inputs`, `--emit scythe` or `--emit c` to replay.

## Player loop investigation

See [the disassembly and controlled trial](PLAYER_UNROLL.md) for the
one-update and two-update variants, balanced trial order and raw samples.
