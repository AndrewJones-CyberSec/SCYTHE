# Scythe development handoff

**Stage** — Planning complete. Compiler implementation has not started.
The owner requested a planning checkpoint before coding. Resume implementation
when the owner gives the go-ahead.

## Resume here

1. Use the SCYTHE checkout on `dev`. Run `git status -sb` and
   `git log -5 --oneline --decorate`. If a fresh checkout starts on `main`,
   fetch `origin dev` and switch to `dev` before making changes.
2. Read [the roadmap](ROADMAP.md) and [Blood findings](docs/blood.md).
   The first deliverable is an editable program the owner can run, break
   and repair. Compiler correctness and speed are both requirements.
3. At implementation start, check `rustc --version`, `cargo --version`,
   `clang --version` and `cc --version`. Install the missing Rust toolchain,
   record the version and verify a native compile and link. Check LLVM
   availability before choosing the backend.
4. Write the first language rules and a Hello World integration test.
   Implement the smallest complete path from a .scy file to a native
   executable. Verify output, exit status and a failing input. Record the
   actual commands here, then continue through the first milestone.

## Planning checkpoint

- Base commit was `76ab8c7` on `main`, containing only README.md.
  Created `dev` for development. See [AGENTS.md](AGENTS.md) for branch policy.
- Reviewed Blood source and documentation at `ff0495dc3c1fca622eb82e8f1429506337dc5e13`.
  The findings are linked above. No Blood build or benchmark was run.
- The initial cloud machine had GCC 14.2.0. Rust, Cargo and Clang were
  absent from PATH. No compiler dependencies were installed for planning.
- No Scythe source, test suite, executable, repair engine or performance
  baseline exists yet. All examples in the roadmap are proposed behavior.
- The owner supplied a white distressed SCYTHE wordmark on black in the
  original conversation. The image is not tracked in this checkout.

## Verification

Documentation checks for this checkpoint cover Git whitespace, local Markdown
links, and paths to source files in the pinned Blood checkout. No executable
tests apply yet. Keep future entries explicit about what ran, what was reused
from cache and what remains untested.
