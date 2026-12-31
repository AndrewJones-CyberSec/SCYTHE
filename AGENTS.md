# Working on Scythe

Read [PROGRESS.md](PROGRESS.md) first for the current state and next action.
Then read [ROADMAP.md](ROADMAP.md) for acceptance criteria and
[the Blood study](docs/blood.md) for the reasoning behind the design.
Before starting a language feature, read its section in
[docs/guidance.md](docs/guidance.md). It lists known pitfalls, a checklist for
adding a type and open design decisions. It is advice. The roadmap sets
the order of work.

- Check `git status -sb` and `git log -5 --oneline --decorate` against the handoff.
  Preserve local edits. Use the existing checkout and the `dev` branch.
  Commit and push verified work to `origin/dev` only. Never merge into
  `main` without the owner's explicit approval. Do not publish releases.
- Prioritize a working native compiler and Reaper. Keep the language
  approachable through syntax, tooling and diagnostics. Preserve predictable
  runtime costs and fast builds. Measure before making performance claims.
- Run relevant tests after meaningful changes. Add a regression case for
  each compiler bug. Exercise real generated executables and check outputs
  and exit codes. Keep checks, assertions and safety rules intact.
- Keep examples, CLI help, `docs/errors.md` and `skills/scythe/SKILL.md` in
  sync with tested behavior. Label proposals clearly. Do not add placeholder commands.
- At each checkpoint update PROGRESS.md with what changed, exact verification
  commands and outcomes, failures or skipped checks, blockers and the next
  concrete task. Update ROADMAP.md when a milestone or priority changes.
  Record design decisions in the repository so resuming requires no chat history.

## Compiler loop

- Check [the Scythe skill](skills/scythe/SKILL.md) for syntax, CLI behavior
  and examples. Consult [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md) before changing
  semantics and [ARCHITECTURE.md](ARCHITECTURE.md) before adding a new layer.
- Build with `cargo build --locked --release`. In this checkout
  `export PATH="$PWD/target/release:$PATH"` activates the binary.
  On the original cloud host first source `/workspace/.scythe-tools/env`.
- Use `cargo test --locked --lib parser` for parser work, `--test llvm` for
  native behavior, `--test reaper` for repairs, `--test reference` for
  explanations, `--test tools` for formatting and lint, and `--test cache` for
  invalidation. Before pushing run `cargo fmt --all -- --check`,
  `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`.
  For releases also run `cargo test --release --locked` and the examples.
- Keep new syntax in src/lexer.rs and src/parser.rs, typing in src/check.rs,
  call edges in src/graph.rs, lowering in src/llvm.rs and host operations in
  runtime/. Extend src/diagnostic.rs when a CLI or JSON message needs data.
  New effects must invalidate cached results in src/cache.rs. Confirm the
  corresponding Reaper coverage probe in a regression test.
- For benchmark changes follow [benchmarks/README.md](benchmarks/README.md).
  Validate results before timing. Compare repeated paired samples with the
  same settings and explicitly record any work omitted through reuse.
