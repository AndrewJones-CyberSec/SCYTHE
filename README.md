# SCYTHE

Scythe is an experimental compiled language for AI and game development.
The `dev` branch builds a native single-file compiler, ScytheC 0.0.1-dev.
This is early development software. [Write your first Scythe program](docs/first-program.md)
to move a player, test the result and use Reaper to fix a typo.

## Windows x64

Use the [Windows guide](docs/windows.md) for a portable build, toolchain
setup and verification. In PowerShell inside the extracted folder, run

```powershell
.\scythe.exe run examples\jump.scy
.\scythe.exe test examples\player.scy --clean
.\scythe.exe run examples\rpg.scy
```

## Linux x64

Use 64-bit Linux with Rust 1.85+, Cargo, a host C compiler, development
headers, a linker and Clang 16+. The tested tools are Rust 1.85.1, GCC 14.2
and Clang 19. Set `SCYTHE_CLANG` to the absolute Clang executable if needed.

```sh
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
scythe run examples/hello.scy
scythe test examples/player_health.scy
scythe build examples/player_health.scy --release
./build/player_health
```

The last command prints **75**. Change the damage in
[examples/player_health.scy](examples/player_health.scy) from 25 to 40
and run `scythe run examples/player_health.scy` to see **60**.
Scythe tools work offline once installed. Cargo's first build fetches locked
dependencies. Use `cargo test --locked --offline` after that.

## Documentation

| Read this | To find |
| --- | --- |
| [Language guide](LANGUAGE_SPEC.md) | Syntax, types and built-ins |
| [Errors and limits](docs/errors.md) | Source diagnostics, runtime errors, exit codes and limits |
| [Architecture](ARCHITECTURE.md) | How the compiler and Reaper work |
| [Roadmap](ROADMAP.md) | What comes next |
| [Progress](PROGRESS.md) | What works today and how it was checked |
| [Guidance](docs/guidance.md) | Pitfalls and open questions for upcoming features |
| [Blood comparison](docs/blood.md) | What Scythe learned from Blood |
| [Measurements](benchmarks/RESULTS.md) | Paired build and runtime measurements with spread |
| [Agent instructions](AGENTS.md) and [skill](skills/scythe/SKILL.md) | Rules for coding agents |

## Try a float

```scythe
fn main() {
    let metres = 2.5
    let seconds = 0.5
    print(metres / seconds)
}
```

Save this as `speed.scy` and run `scythe run speed.scy`. It prints `5`.
A decimal is a native 64-bit `float`. Write `2.5f32` for 32-bit values.
Use `float(count)` to convert an integer before division. A number's type
stays fixed, even when you reassign it.

## Understand an error

Run `scythe check examples/broken/variable.scy`. The error points at
`damgae`. Use `scythe explain E0302` to look up the ID offline, then
`scythe repair examples/broken/variable.scy` to see the proposed change
to `damage`. Check which test reached the edit. Preview leaves the source
untouched.

## Try Reaper

Use a copy so the broken example remains available. Preview is the default.

```sh
mkdir -p build
cp examples/broken/comparison.scy build/demo.scy
scythe repair build/demo.scy
scythe repair build/demo.scy --apply
scythe run build/demo.scy
```

You should see `=>` change to `>=` and the program print `true`. Try
`typo.scy`, `parenthesis.scy` and `field.scy` from the same folder. Reaper
can also fix a unique function spelling mistake, close an unambiguous
missing parenthesis and correct misspelled variable and field reads.
It leaves unknown assignment targets and `mut` arguments for manual review.

Reaper previews exact edits and runs the candidate's tests. It refuses to
edit tests or write untested changes. Every edited expression must execute in
a passing test. That verifies execution and the assertions you wrote. It
cannot prove a change matches your intent. Review the preview and include
meaningful tests. Only run builds, tests and repairs on trusted code.

## Format and lint

`scythe fmt examples/jump.scy` previews the formatted file. Add `--check`
to report differences without printing the source, or `--write` to save
spacing and indentation changes. Comments, literals and line endings stay
intact. Formatting requires valid syntax. Name and type errors can wait.

`scythe lint examples/jump.scy` reports functions unreachable from `main`
and the file's tests. It follows calls through recursion and both sides
of conditions. It never deletes code. Use `--json` on either tool for
machine-readable output. Both work without Clang.

## Inspect a program

```sh
scythe map examples/player_health.scy
scythe inspect examples/player_health.scy remaining
scythe callers examples/player_health.scy remaining
scythe dependencies examples/player_health.scy main --json
scythe test examples/player_health.scy --clean
```

Checks and queries require no linker. Tests reuse unchanged, deterministic
passes. Use `--clean` for a fresh run and `--json` for executed and cached
counts. The [benchmark harness](benchmarks/README.md) compares the same
workloads with Blood. See [the findings](docs/blood.md).

## Programs to try

| File in [examples](examples) | Try it |
| --- | --- |
| [hello.scy](examples/hello.scy) | Change the greeting and run it again |
| [player_health.scy](examples/player_health.scy) | Change damage, then run the two assertions |
| [player.scy](examples/player.scy) | Change a player's health through `damage(mut player, 25)` |
| [jump.scy](examples/jump.scy) | Change the starting lift or gravity to see a different jump |
| [learn.scy](examples/learn.scy) | Train a tiny model with two `f32` weights. Compare one round with 64 |
| [distance.scy](examples/distance.scy) | Enter `1.5 2` and check the straight-line distance is 2.5 |
| [calculator.scy](examples/calculator.scy) | Enter 21, then 3, then 2 to multiply |
| [fibonacci.scy](examples/fibonacci.scy) | Print the first twelve terms |
| [primes.scy](examples/primes.scy) | Find all primes up to 100 |
| [guessing_game.scy](examples/guessing_game.scy) | Guess a secret number between 1 and 20 |
| [rpg.scy](examples/rpg.scy) | Choose your route to the lighthouse in *The Tide Bell* |

```sh
scythe run examples/guessing_game.scy
scythe run examples/rpg.scy
```

### Current limits

The compiler supports one source file at a time, checked signed integers,
native `f32` and `float` (`f64`), booleans, literal strings, flat structs and
explicit mutable arguments. There are no modules, arrays, package registry
or general ownership checker. Linux x86-64 was tested directly. The portable build
passed [native Windows x64 example checks](docs/windows.md#what-was-tested).
Executables require the host C runtime. Invalid numeric
input and integer overflow stop the program. Floating-point arithmetic
follows IEEE 754 and can produce infinity or NaN. Runtime testing is process
isolation for failures, not a security sandbox. Use the
[Scythe skill](skills/scythe/SKILL.md) when working with an agent.
