# SCYTHE

Scythe is an experimental compiled language for AI and game development.
The `dev` branch builds a native single-file compiler, ScytheC 0.0.1-dev.
This is early development software.

## First run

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

Read the [language guide](LANGUAGE_SPEC.md), [architecture](ARCHITECTURE.md),
[roadmap](ROADMAP.md) and [handoff](PROGRESS.md) for the current scope.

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
`typo.scy` and `parenthesis.scy` from the same folder. A unique function-name
typo, a clearly missing closing parenthesis and a reversed comparison operator
are the three initial corrections.

Reaper previews exact edits and runs the candidate's tests. It refuses to
edit tests or write untested changes. Every edited expression must execute in
a passing test. That verifies execution and the assertions you wrote. It
cannot prove a change matches your intent. Review the preview and include
meaningful tests. Only run builds, tests and repairs on trusted code.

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
