# Scythe on Windows x64

The Windows build runs the same parser, checker, LLVM backend, test runner
and Reaper as Linux. It produces native console programs. The portable
build uses the Windows GNU target and LLVM-MinGW UCRT. This development
build is unsigned and has no installer.

## What was tested

The project owner tested the portable build at `6ce67f6` on native Windows
x64. All 11 examples built in development and release modes. Their 18
Scythe tests passed in each mode. Reaper repaired all four broken examples
with `--apply`. The RPG reached KEEPER OF THE TIDE.

The owner did not run the Rust test suite on native Windows. The separate
cross-build check ran 104 Rust release tests under Wine 10 on Linux.
The native source-build instructions below still need independent verification.

For the later `8f22ca7` build, the Windows GNU release suite passed 113
tests under Wine 10. The Unix-only symlink test accounts for the extra
test in the Linux suite. Under Wine the updated portable kit built 11
examples and passed 18 example tests in each mode, applied all five
repairs and reached KEEPER OF THE TIDE. The fifth repair corrects a
variable read. Native Windows results above apply to `6ce67f6`.

## Start with a portable build

Extract the whole folder to a short, writable path, such as C:\Scythe. Keep
the toolchain folder beside scythe.exe. Open PowerShell in that folder.
No Rust installation is needed to run the portable compiler.

    .\scythe.exe version
    .\scythe.exe run examples\player.scy
    .\scythe.exe run examples\jump.scy
    .\scythe.exe test examples\learn.scy --clean
    .\scythe.exe build examples\rpg.scy --release
    .\build\rpg.exe

Player should print 75. The jump peaks at four metres. Try changing the
initial lift in examples\jump.scy. The demos folder in the portable build
also contains precompiled programs that work without a compiler.

To test Reaper without changing an example, start with a new file name.

    Copy-Item examples\broken\field.scy my-player.scy
    .\scythe.exe repair my-player.scy
    .\scythe.exe repair my-player.scy --apply
    .\scythe.exe run my-player.scy

The preview should suggest health and identify a passing test. Applying
changes only the copy. The last command prints true.

## Tools added after the native check

On a newer build, check `.\scythe.exe --help` for the following commands.
The original `6ce67f6` archive predates them.

```powershell
.\scythe.exe explain E0302
.\scythe.exe repair examples\broken\variable.scy
.\scythe.exe fmt examples\jump.scy --check
.\scythe.exe lint examples\jump.scy
```

See the [first program guide](first-program.md) to try a repair on your
own example.

## Build from source

Install Rust 1.85 or later via rustup, including the stable
x86_64-pc-windows-gnu toolchain. Extract the full
[LLVM-MinGW x64 UCRT archive](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215)
and adjust the first path below. Use the full distribution for Cargo builds,
including the C headers. The smaller portable kit is for compiling .scy files.
Run from a checkout of the dev branch.

    $tools = 'C:\Tools\llvm-mingw-20261215-ucrt-x86_64\bin'
    $env:Path = "$tools;$env:Path"
    $env:CC = "$tools\clang.exe"
    $env:AR = "$tools\llvm-ar.exe"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $env:CC
    $env:SCYTHE_CLANG = $env:CC
    rustup toolchain install stable-x86_64-pc-windows-gnu
    cargo +stable-x86_64-pc-windows-gnu build --locked --release
    .\target\release\scythe.exe run examples\hello.scy
    cargo +stable-x86_64-pc-windows-gnu test --locked --release

The PowerShell source-build commands are a recipe for native Windows.
The verified compiler here was cross-built from Linux using Rust 1.85.1,
MinGW-w64 GCC 14.2 and the x86_64-pc-windows-gnu Rust target. Its runtime
objects use the GNU ABI. A stock MSVC-target Clang or clang-cl is not a
drop-in linker for these objects. Use LLVM-MinGW. The tested Windows archive
was llvm-mingw-20261215-ucrt-x86_64.zip with Clang and LLD 23.1.8. Its SHA-256
was 3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797.

Scythe first checks SCYTHE_CLANG, then toolchain\bin\clang.exe beside the
compiler, then clang.exe on PATH. Remove a stale override with
Remove-Item Env:SCYTHE_CLANG in the current PowerShell session. Do not move
only the Clang executable. Its libraries, linker and target configuration
files must stay together. If the toolchain changes, rerun tests with --clean.

## Reproduce from the original cloud host

The following local installations are separate from the default cloud
setup draft. Use them only when the paths exist. On another Linux host,
install the Rust Windows target, a MinGW-w64 C cross compiler and Wine,
then make the Windows LLVM-MinGW bin directory visible in Wine.

    (
      . /workspace/.scythe-tools/windows-gnu/env
      . /workspace/.scythe-tools/wine/env
      export WINEPATH='Z:\workspace\.scythe-tools\win-clang\bin'
      export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine
      cargo build --release --locked --offline --target x86_64-pc-windows-gnu
      cargo test --release --locked --offline --target x86_64-pc-windows-gnu
      wine "$PWD/target/x86_64-pc-windows-gnu/release/scythe.exe" run examples/learn.scy
    )

The host compiler sets CC and AR to the cross tools and
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER to the cross GCC executable. Build
the compiler separately for each host. Scythe currently compiles programs for
the same operating system as the running compiler.
