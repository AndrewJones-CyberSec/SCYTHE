#!/usr/bin/env python3
"""Run from the Scythe repository root on Linux x86-64 with Python 3.11+."""

import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
import time

OTHER_CASES = ("game", "neuron", "physics", "primes")
REPO = Path.cwd()
if not (REPO / "benchmarks" / "compare.py").is_file():
    sys.exit("Run this experiment from the Scythe repository root.")
sys.dont_write_bytecode = True
sys.path.insert(0, str(REPO / "benchmarks"))
from compare import PACKAGE, WORKLOADS, executable, metadata, require, validate_fixture


def command(argv, **kwargs):
    return subprocess.run(argv, timeout=120, check=True, **kwargs)


def build(folder, tools, extra_targets, player_only=False):
    """Capture Scythe's original LLVM input, keeping its checked runtime and flags."""
    wrapper = folder / "capture"
    wrapper.write_text("""#!/bin/sh
set -eu
cp program.ll "$SAVE.ll"
cp runtime.o "$SAVE-runtime.o"
exec "$CLANG" "$@"
""")
    wrapper.chmod(0o700)
    env = {**os.environ, "SCYTHE_CLANG": str(wrapper), "CLANG": str(tools["clang"]),
           "BLOOD_CC": str(tools["clang"]), "BLOOD_CPU": "generic"}

    def link(case, name, *flags):
        command([tools["clang"], "-O3", "-Wno-override-module", f"{case}.ll",
                 f"{case}-runtime.o", "-o", f"{case}-{name}", "-Wl,--gc-sections",
                 "-lm", *flags], cwd=folder)

    for case in (["player"] if player_only else ["player", *OTHER_CASES]):
        validate_fixture(case)
        source = shutil.copy(REPO / "benchmarks" / f"{case}.scy", folder)
        command([tools["scythe"], "build", source, "--release", "-o", f"{case}-base"],
                cwd=folder, env={**env, "SAVE": str(folder / case)})
        link(case, "u2", "-mllvm", "-unroll-count=2", "-Rpass=loop-unroll")

    targets = [("blood", "generic")]
    if player_only:
        targets.append(("blood-u1", "generic"))
    if extra_targets:
        link("player", "scy-default", "-march=x86-64-v3")
        link("player", "scy-native", "-march=native")
        targets.extend([("blood-default", None), ("blood-native", "native")])
    for label, cpu in targets:
        project = folder / label
        project.mkdir()
        (project / "package.blood").write_text(PACKAGE)
        shutil.copy(REPO / "benchmarks/player.blood", project / "main.blood")
        blood_env = env.copy()
        if label == "blood-u1":
            # Blood passes the IR after "--". Add flags before it, only for compilation.
            driver = folder / "single-update"
            driver.write_text("""#!/bin/sh
set -eu
if [ "$1" = -c ]; then
    set -- -mllvm -unroll-count=1 "$@"
fi
exec "$CLANG" "$@"
""")
            driver.chmod(0o700)
            blood_env["BLOOD_CC"] = str(driver)
            blood_env["XDG_CACHE_HOME"] = str(folder / "single-cache")
        if cpu is None:
            del blood_env["BLOOD_CPU"]
        else:
            blood_env["BLOOD_CPU"] = cpu
        command([tools["blood"], "build", "--offline", "--release", "--opt", "3",
                 "-o", folder / f"player-{label}"], cwd=project, env=blood_env)


def exercise(binary, n, expected):
    payload = f"{n}\n".encode()
    begin = time.perf_counter_ns()
    p = command([binary], input=payload, capture_output=True)
    ms = (time.perf_counter_ns() - begin) / 1e6
    require(p.stdout == f"{expected}\n".encode() and not p.stderr,
            f"{binary}, input {n}: expected {expected}, got {p.stdout!r}, {p.stderr!r}")
    return ms


def series(folder, case, variants, cycles, verify_only, fixed_frames=None):
    answer, base, probes, _ = WORKLOADS[case]
    paths = {v: folder / f"{case}-{v}" for v in variants}
    probes = [[n, answer(n)] for n in [*probes, base]]
    hashes = {}
    for variant, binary in paths.items():
        hashes[variant] = hashlib.sha256(binary.read_bytes()).hexdigest()
        with binary.with_suffix(".asm").open("wb") as stream:
            command(["objdump", "-d", "-M", "intel", binary], stdout=stream)
        for n, expected in probes:
            exercise(binary, n, expected)
    # Standard runs try all orderings. Long runs rotate and reverse the order.
    orders = list(itertools.permutations(variants))
    samples = []
    for block in range(0 if verify_only else cycles):
        n = fixed_frames if fixed_frames is not None else base + block * 101
        expected = answer(n)
        if fixed_frames is None:
            random.Random(25241 + block).shuffle(orders)
        else:
            # Each pair reverses the order to balance every head-to-head comparison.
            first = variants[block % len(variants):] + variants[:block % len(variants)]
            orders = [first, first[::-1]]
        for order in orders:
            elapsed = {v: exercise(paths[v], n, expected) for v in order}
            samples.append({"input": n, "expected": expected, "order": order, "ms": elapsed})
    return summarize(hashes, probes, samples)


def summarize(hashes, probes, samples):
    medians = {v: statistics.median(s["ms"][v] for s in samples) for v in hashes} if samples else {}
    return {"sha256": hashes, "probes": probes, "median_ms": medians, "samples": samples}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory outside the repository")
    parser.add_argument("--extra-targets", action="store_true", help="requires an x86-64-v3 CPU")
    parser.add_argument("--long-player", action="store_true",
                        help="only Player, ten trials per variant at 1.5 billion frames")
    parser.add_argument("--verify-only", action="store_true")
    parser.add_argument("--scythe", default=str(REPO / "target/release/scythe"))
    args = parser.parse_args()
    folder = args.output.resolve()
    if folder.is_relative_to(REPO):
        parser.error("place the output outside the repository")
    folder.mkdir(parents=True)
    tools = {"scythe": executable(args.scythe), "clang": executable("clang"),
             "blood": executable("blood")}
    report = metadata(tools)
    report["cpu_affinity"] = sorted(os.sched_getaffinity(0))
    build(folder, tools, args.extra_targets, args.long_player)
    variants = ["base", "blood", "u2"]
    if args.long_player:
        variants.append("blood-u1")
    cases = [("player", "player", variants, 4)]
    if not args.long_player:
        cases.extend((case, case, ["base", "u2"], 9) for case in OTHER_CASES)
    if args.extra_targets:
        cases.extend([("v3", "player", ["scy-default", "blood-default"], 9),
                      ("native", "player", ["scy-native", "blood-native"], 9)])
    for key, case, variants, cycles in cases:
        if args.long_player:
            report[key] = series(folder, case, variants, 5, args.verify_only, 1_500_000_000)
        else:
            report[key] = series(folder, case, variants, cycles, args.verify_only)
        print(key, report[key]["median_ms"], flush=True)
    (folder / "results.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
