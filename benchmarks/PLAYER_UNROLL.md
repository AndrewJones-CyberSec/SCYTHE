# Does unrolling the Player loop twice help?

**The loop shape depends on the toolchain.** On the same cloud CPU,
Clang 19.1.7 produced one update per pass for both languages. With Clang
23.1.8, Blood does two and Scythe does one. Both keep the live Player
values in registers. These results give us a reason to study loop
optimization while keeping the current struct design.

## Clang 23.1.8 recheck

The owner reported a Ryzen 7 9800X3D running Fedora under WSL at
`40ce812`. At 1,500,000,000 frames, the median of ten runs was 1,170 ms
for Blood and 1,459 ms for Scythe. Scythe took 24.7% longer. The observed
loop counts were two and one respectively. We have no individual samples
or forced-unroll measurements from that host.

### Cloud measurements

I rebuilt Scythe from `40ce812` with Rust 1.85.1. The following runs used
Debian 13, core 2 of a shared Xeon Platinum 8573C, the upstream Linux x64
Clang 23.1.8 release and Blood 0.0.28 with `BLOOD_CPU=generic`. Each cell
shows median milliseconds and the first and third quartiles over ten runs
at 1.5 billion frames. The Ryzen observations above are a separate dataset.

| Build | Updates per pass | [Initial run](player_23_pilot.json) | [Run with both controls](player_23_controls.json) |
| --- | ---: | ---: | ---: |
| Scythe default | 1 | 3042.53 [3031.77–3241.13] | 3598.79 [3037.37–4781.47] |
| Scythe forced 2× | 2 | 2948.58 [2763.64–3018.34] | 3352.75 [2936.96–4050.64] |
| Blood generic | 2 | 2719.06 [2664.25–2792.91] | 3139.92 [2853.52–3484.85] |
| Blood forced 1× | 1 | — | 3353.02 [3202.59–4464.20] |

The pilot ran while the script was under development. The clean run
at `e67f971` added the Blood control. Hashes for the other three binaries
matched across runs. In the four-way run, forcing two updates reduced
Scythe's median by 6.8% and won 7/10 pairs. Forcing one increased Blood's
median by 6.8% and lost 9/10 pairs. Blood still beat forced Scythe in
9/10 pairs. The evidence supports a contribution from unrolling. It
cannot isolate the cause of the Ryzen gap. The flag also changes branches,
register use and code layout. Timing variation was large on this shared
host. Keep the compiler defaults pending broader measurements.

### Assembly checks

- Scythe decrements `rax` by one at `11d8` and branches to `11b0`.
  Forced Scythe checks for one remaining frame between the two updates
  and subtracts two at `1204`.
- Blood subtracts two from `rcx` at `ccd7`, branches back to `cc80`
  and handles an odd frame afterward. Its one-update control decrements
  `rdx` at `be00`. Each score addition retains its overflow branch.
- Rebuilding the same pair with Clang 19.1.7 yielded a decrement of one
  in both. Rechecking the `6ce67f6` Scythe binary with Clang 23.1.8
  again gave one. In the untimed `--extra-targets` check, Blood's
  x86-64-v3 and native main loops subtracted four, with a one-at-a-time
  tail. A tail alone can give a misleading count.

### Reproduce the long run

To reproduce the compiler revision on Linux x64, use the current runner
from the repository root. Put the Linux Clang 23.1.8 `bin` directory
first on PATH. Pick an available core. The Player fixtures are unchanged
since `40ce812`.

```sh
work=$(mktemp -d)
git archive 40ce812 | tar -xf - -C "$work"
(cd "$work" && cargo build --release --locked)
clang --version
taskset -c 2 python3 -B benchmarks/player_unroll.py "$work/run" \
    --scythe "$work/target/release/scythe" --long-player
for variant in base blood u2 blood-u1; do
    grep -B45 -m1 -E 'imul.*0x3e8' "$work/run/player-$variant.asm"
done
```

The fixed-size mode checks short inputs, including odd frame counts, before
timing ten runs per variant. Each group of four runs is followed by the
reverse order. Every timed executable must print `83500000000000`, from
100 million complete lives worth 835 points each, with zero health left.
The `blood-u1` control uses a separate object cache and adds
`-mllvm -unroll-count=1` to Blood’s Clang compilation steps. Check
the disassembly after any toolchain change. The JSON `commit` and `dirty` fields describe the runner checkout.
`sha256.scythe` identifies the external compiler.

## Clang 19.1.7 baseline

### Reproduce

From the Scythe repository root on Linux x86-64, use Python 3.11+, GNU
binutils, Clang 19.1.7 and Blood 0.0.28 on PATH. The optional extra targets
require an x86-64-v3 capable CPU. Choose an available CPU and a fresh output
directory outside the checkout.

```sh
cargo build --locked --release
taskset -c 2 python3 -B benchmarks/player_unroll.py /tmp/scythe-loop --extra-targets
grep -B23 -m1 -E 'imul.*0x3e8' /tmp/scythe-loop/player-blood.asm
objdump -d -M intel --disassemble=main /tmp/scythe-loop/player-base
objdump -d -M intel --disassemble=main /tmp/scythe-loop/player-u2
```

The runner stages copies of the original programs, captures the Scythe
compiler's LLVM and runtime object at the Clang invocation, and relinks
with only `-mllvm -unroll-count=2` added for the experiment. The Clang
remark reports which loops unrolled. Blood uses `--release --opt 3` and
`BLOOD_CPU=generic` for the primary comparison. Output includes assembly,
binary hashes, input and answer pairs, order, and raw wall times in
`results.json`. Use `--verify-only` to skip timed blocks.

### Observed code

At revision `497d8ff`, generic Scythe ran one health update, one checked
score addition, then `dec rax` and `jne` back to the loop head. Blood
0.0.28 did the same with `dec rdx`. Their loop address ranges here were
`11b0–11df` and `ca00–ca32`. Blood's default x86-64-v3 and native builds
also decremented by one. The forced Scythe variant decremented by two,
with an odd-count exit and two overflow checks. A separate test placing
`llvm.loop.unroll.count = 2` only on the Player loop generated the same
binary as the global flag. Each update depends on the previous health,
limiting how much work the CPU can do in parallel.

### Measurements

The shared Xeon Platinum 8573C cloud host ran these on core 2. Values
show the median in ms with the first and third quartiles in brackets.

| Program | Scythe default | Scythe forced 2× | Blood | Samples per variant |
| --- | ---: | ---: | ---: | ---: |
| Player, generic | 101.90 [95.76–110.94] | 102.40 [100.03–109.18] | 102.45 [99.72–113.88] | 24 |
| Player, x86-64-v3 | 108.30 [100.93–130.22] | — | 109.18 [102.70–123.40] | 18 |
| Player, native CPU | 106.58 [102.35–123.69] | — | 107.64 [101.21–119.84] | 18 |
| Game | 145.70 [131.16–155.20] | 119.56 [105.10–140.04] | — | 18 |
| Neuron | 179.92 [175.06–188.47] | 183.62 [173.04–191.63] | — | 18 |
| Physics | 267.04 [252.87–297.65] | 283.06 [267.59–304.47] | — | 18 |
| Primes | 101.51 [95.83–105.81] | 100.85 [95.93–106.32] | — | 18 |

Every block tried every execution order with the same input. Inputs
started at the standard benchmark sizes, including 50 million Player
frames, and increased by 101 between blocks. Each sample includes process
startup and console I/O. Every answer matched its independent Python
reference. The default and forced builds separately passed eight
expected integer traps. Forced unrolling won 10 of 24 Player comparisons
and grew that binary's text by 48 bytes. Game merits a focused follow-up.
Physics already unrolled by two by default, and forcing it changed the
exit code shape and produced a slower median.

[Raw samples](player_unroll_samples.json) come from the exploratory run.
Windows development was in progress in the checkout. The experiment
used a fixed compiler executable and verified unchanged fixtures.
The consolidated runner reproduced all 15 executable hashes and passed
the same correctness probes. Host contention and wide timing variation
limit what these numbers can establish. Repeat on an idle host before
drawing conclusions about close results.
