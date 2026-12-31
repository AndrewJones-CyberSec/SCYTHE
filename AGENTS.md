# Working on Scythe

Read [PROGRESS.md](PROGRESS.md) first for the current state and next action.
Then read [ROADMAP.md](ROADMAP.md) for acceptance criteria and
[the Blood study](docs/blood.md) for the reasoning behind the design.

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
- Keep examples, CLI help and eventually `skills/scythe/SKILL.md` in sync
  with tested behavior. Label proposals clearly. Do not add placeholder commands.
- At each checkpoint update PROGRESS.md with what changed, exact verification
  commands and outcomes, failures or skipped checks, blockers and the next
  concrete task. Update ROADMAP.md when a milestone or priority changes.
  Record design decisions in the repository so resuming requires no chat history.
