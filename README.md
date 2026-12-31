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
