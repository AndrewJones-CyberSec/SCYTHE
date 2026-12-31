#!/usr/bin/env python3
"""Verify paired Scythe/Blood fixtures, then time real compiler and binary invocations."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time


HERE = Path(__file__).resolve().parent
LANGUAGES = ("scythe", "blood")
PACKAGE = 'Package { name: "twins", version: "0.1.0", entry: "twins.main" }\n'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def executable(name):
    path = shutil.which(name)
    require(path, f"Cannot find {name}. See benchmarks/README.md for installation.")
    return Path(path).absolute()


def invoke(cmd, cwd, env, *, stdin=b"", status=0):
    start = time.perf_counter_ns()
    proc = subprocess.run(cmd, input=stdin, capture_output=True, cwd=cwd, env=env, timeout=120)
    elapsed = time.perf_counter_ns() - start
    if status is not None and proc.returncode != status:
        output = (proc.stderr or proc.stdout).decode(errors="replace")
        raise ValueError(f"{cmd} exited {proc.returncode}, expected {status}\n{output[:1500]}")
    return proc, elapsed


def fixture(case, language):
    suffix = "scy" if language == "scythe" else "blood"
    return (HERE / f"{case}.{suffix}").read_text(encoding="utf-8")


def validate_fixture(case):
    """Only main (I/O), namespace, visibility and the i64 spelling may differ."""
    def normalized(source):
        head, tail = source.replace("pub fn main()", "fn main()").split("fn main()")
        tests = tail[tail.index('test "'):]
        body = head.removeprefix("namespace twins\n\n").replace("priv fn ", "fn ") + tests
        return body.replace("priv struct ", "struct ").replace("i64", "int")

    a, b = (normalized(fixture(case, lang)) for lang in LANGUAGES)
    require(a == b, f"{case} kernels or tests have diverged")


class Project:
    """All writes, including intentional syntax errors, go to disposable copies."""

    def __init__(self, root, case, lang, tools):
        self.root, self.lang = root / "src", lang
        self.root.mkdir(parents=True)
        self.compiler = tools[lang]
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith(("SCYTHE_", "BLOOD_"))}
        self.env.update(HOME=str(root), XDG_CACHE_HOME=str(root / ".cache"),
                        BLOOD_CC=str(tools["clang"]), BLOOD_CPU="generic",
                        SCYTHE_CLANG=str(tools["clang"]))
        if lang == "blood":
            (self.root / "package.blood").write_text(PACKAGE, encoding="utf-8")
        self.file = self.root / ("main.scy" if lang == "scythe" else "main.blood")
        self.initial = fixture(case, lang)
        self.write(self.initial)
        self.binary = self.root / "app"

    def write(self, source):
        self.file.write_text(source, encoding="utf-8")

    def call(self, command, *args, status=0):
        cmd = [self.compiler, command]
        if self.lang == "scythe" or command == "check":
            cmd.append(self.file.name)
        elif command == "build":
            cmd.extend(["--opt", "3", "--offline"])
        return invoke([*cmd, *args], self.root, self.env, status=status)

    def build(self):
        _, elapsed = self.call("build", "--release", "-o", self.binary.name)
        require(self.binary.is_file(), f"{self.lang} did not produce a binary")
        return elapsed

    def run(self, n, expected):
        proc, elapsed = invoke([self.binary], self.root, self.env, stdin=f"{n}\n".encode())
        require(proc.stdout == f"{expected}\n".encode() and not proc.stderr,
                f"{self.lang} input {n} expected {expected}, got {proc.stdout!r} {proc.stderr!r}")
        return elapsed

    def tests(self, passed, failed=0):
        proc, elapsed = self.call("test", "--json", status=int(failed != 0))
        result = json.loads(proc.stdout)
        require((result["passed"], result["failed"]) == (passed, failed),
                f"{self.lang} test verdict mismatch: {result}")
        cached = result.get("cached", 0)
        ran = result.get("executed", len(result.get("tests", [])))
        require(ran + cached == passed + failed, f"{self.lang} test selection mismatch")
        if failed:
            if self.lang == "scythe":
                names = [test["name"] for test in result["tests"] if not test["ok"]]
            else:
                names = [case["name"].removeprefix("twins.") for case in result["choices"]
                         if case["observation"]["stop"] == "Failed"]
            require(names == ["recursion"], f"unexpected {self.lang} test failure: {names}")
        return {"executed": ran, "cached": cached, "passed": passed, "failed": failed}, elapsed


def repair(project, name, malformed):
    """Exercise the appropriate tool on the same error in both languages."""
    if name in ("type", "ambiguous"):
        if project.lang == "scythe":
            project.call("repair", "--apply", status=1)
            require(project.file.read_text(encoding="utf-8") == malformed,
                    f"Reaper applied an unverified {name} correction")
            return "refused"
        return "not attempted"

    if project.lang == "scythe":
        proc, _ = project.call("repair", "--apply", "--json")
        result = json.loads(proc.stdout)
        require(result["applied"] and result["verified"] and result["verification"]["passed"] == 5,
                f"Reaper did not verify the {name} correction")
        covering_test = "short circuit" if name == "operator" else "recursion"
        require(len(result["edits"]) == 1 and covering_test in result["edits"][0]["exercised_by"],
                f"Missing test coverage for {name}")
    else:
        # Lint fixes operate on checked code. Record a load refusal separately.
        proc, _ = project.call("lint", "--fix", project.file.name, "--json", status=None)
        if proc.returncode == 1 and json.loads(proc.stdout).get("stage") == "load":
            require(project.file.read_text(encoding="utf-8") == malformed,
                    "lint wrote a change despite refusing input")
            return "refused during load"
        require(proc.returncode == 0, f"unexpected lint error: {proc.stdout!r}")
    require(project.file.read_text(encoding="utf-8") == project.initial,
            f"{project.lang} did not restore the original after {name}")
    project.tests(5)
    return "restored and retested"


def rejection(project, name, malformed):
    project.write(malformed)
    proc, _ = project.call("check", "--json", status=1)
    result = json.loads(proc.stdout)
    require(result["ok"] is False and result["diagnostics"], f"missing {name} diagnostic")
    finding = result["diagnostics"][0]
    return finding.splitlines()[0] if isinstance(finding, str) else finding["code"]


def verify_player(project):
    """Each defect starts from a valid pair of distinct, independently mutable players."""
    call = "hit(mut player, mut rival, 7)"
    fields = 'name: "Andrew", health: 100, score: 0'
    rejected = {}
    for name, correct, broken in [
        ("missing_mut", call, "hit(player, mut rival, 7)"),
        ("aliased_mut", call, "hit(mut player, mut player, 7)"),
        ("write_readonly", "return player.health", "player.health = 50\n    return player.health"),
        ("unknown_field", "return player.health", "return player.stamina"),
        ("field_type", "player.health = 100", "player.health = false"),
        ("missing_field", fields, 'name: "Andrew", health: 100'),
        ("duplicate_field", fields, fields + ", health: 90"),
    ]:
        require(project.initial.count(correct) == 1, f"could not inject {name} error")
        rejected[name] = rejection(project, name, project.initial.replace(correct, broken))
    project.write(project.initial)
    project.call("check")
    return rejected


def verify_parity(project):
    """Check the release binary's arithmetic guards and both tools' rejection paths."""
    project.run(42, 43)
    project.run(2**63 - 2, 2**63 - 1)
    project.run(-(2**63) + 1, -(2**63) + 2)
    traps = {2**63 - 1: "overflow", -(2**63): "overflow", -1: "overflow", -3: "overflow",
             -4: "overflow", -5: "overflow", 0: "zero", -2: "zero"}
    for n, reason in traps.items():
        proc, _ = invoke([project.binary], project.root, project.env,
                         stdin=f"{n}\n".encode(), status=None)
        require(proc.returncode > 0 and reason.encode() in proc.stderr and not proc.stdout,
                f"{project.lang} failed to report {reason} for input {n}: {proc.stderr!r}")

    original = project.initial
    project.write(original.replace("tenth() == 55", "tenth() == 54"))
    failed, _ = project.tests(4, failed=1)
    project.write(original)
    project.tests(5)
    project.write(original.replace("if n < 2 { return n }", "if n < 2 { return n + 1 }"))
    changed, _ = project.tests(4, failed=1)
    project.write(original[:original.index('test "')])
    proc, _ = project.call("test", "--json", status=2)
    empty = json.loads(proc.stdout)
    require(not empty["ok"] and empty["passed"] == empty["failed"] == 0,
            f"{project.lang} failed to distinguish an empty test selection")

    diagnostic_checks, repairs = {}, {}
    for name, correct, broken in [
        ("type", "return fib(n - 1) + fib(n - 2)", "return false"),
        ("typo", "return fib(n - 1)", "return fbi(n - 1)"),
        ("parenthesis", "return fib(10)", "return fib(10"),
        ("ambiguous", "fib(n - 2)", "fib(n - 2"),
        ("operator", "n == 0 || 100 / n >= 2", "n == 0 || 100 / n => 2"),
    ]:
        require(original.count(correct) == 1, f"could not inject {name} error")
        malformed = original.replace(correct, broken)
        diagnostic_checks[name] = rejection(project, name, malformed)
        repairs[name] = repair(project, name, malformed)

    if project.lang == "blood":
        # Positive control for Blood. Scythe does not have an explicit clone operation.
        project.write(original.replace("if n < 2 { return n }", "if n < 2 { return n.clone() }"))
        project.tests(5)
        proc, _ = project.call("lint", "--fix", project.file.name, "--json")
        result = json.loads(proc.stdout)
        require(result["written"] and result["sites"] == 1 and
                project.file.read_text(encoding="utf-8") == original,
                "Blood did not remove the redundant clone")
        project.tests(5)
        repairs["redundant_clone_control"] = "restored and retested"
    project.write(original)
    project.call("check")
    return {"traps": traps, "failing_test": failed, "changed_helper": changed, "no_tests_exit": 2,
            "rejected": diagnostic_checks, "repairs": repairs}


def prime_count(n):
    # Sieve of Eratosthenes, independent of both trial-division programs.
    prime = bytearray(b"\x01") * (n + 1)
    prime[:2] = b"\x00\x00"
    for i in range(2, math.isqrt(n) + 1):
        if prime[i]:
            prime[i*i::i] = bytes((n - i*i) // i + 1)
    return sum(prime)


def game_score(n):
    # The horizontal triangle wave repeats every 512 frames. Each jump lasts 47.
    def total(period, position):
        rounds, tail = divmod(n, period)
        cycle = [position(t) for t in range(1, period + 1)]
        return rounds * sum(cycle) + sum(cycle[:tail])

    return total(512, lambda t: 4 * min(t, 512 - t)) + total(47, lambda t: t * (47 - t) // 2)


def player_score(frames):
    # Each life awards 7, 14, ..., 98 and finally 100 points. A respawn
    # happens on the next frame, leaving zero health visible on hit 15.
    if frames <= 0:
        return 100
    lives, hits = divmod(frames, 15)
    score = 835 * lives + 7 * hits * (hits + 1) // 2
    health = 100 - 7 * hits if hits else 0
    return score * 1000 + health


# Independent answer, timed input, smaller probes, one-line arithmetic edit.
WORKLOADS = {
    "primes": (prime_count, 1_000_000, [1, 100], "return count"),
    "game": (game_score, 50_000_000, [0, 513], "return score"),
    "player": (player_score, 50_000_000, [0, 1, 14, 15, 16],
               "return rival.score * 1000 + remaining(player)"),
}


def compare(case, projects, tools, runs, runtime_runs):
    oracle, base, _, edit = WORKLOADS[case]
    samples = {k: {lang: [] for lang in LANGUAGES}
               for k in ["build", "first_test", "check", "edit_check", "warm_test", "runtime"]}
    tests = {lang: [] for lang in LANGUAGES}
    inputs = []
    for pair in range(runtime_runs // 2):
        n = base + 101 * pair
        expected = oracle(n)
        inputs.extend([[n, expected], [n, expected]])
    for index in range(runs):
        n, expected = inputs[index]
        order = LANGUAGES if index % 2 == 0 else LANGUAGES[::-1]
        for lang in order:
            p = projects[lang]
            with tempfile.TemporaryDirectory(prefix="scythe-build-") as work:
                fresh = Project(Path(work) / lang, case, lang, tools)
                samples["build"][lang].append(fresh.build())
                fresh.run(n, expected)
                counts, elapsed = fresh.tests(1)
                require(counts["executed"] == 1, "unexpected cached verdict in a fresh test run")
                samples["first_test"][lang].append(elapsed)
            samples["check"][lang].append(p.call("check")[1])
            require(p.initial.count(edit) == 1, f"missing edit site in {case}")
            p.write(p.initial.replace(edit, f"{edit} + {index + 1}"))
            samples["edit_check"][lang].append(p.call("check")[1])
            p.write(p.initial)
            p.call("check")
            counts, elapsed = p.tests(1)
            tests[lang].append(counts)
            samples["warm_test"][lang].append(elapsed)
    for index, (n, expected) in enumerate(inputs):
        for lang in (LANGUAGES if index % 2 == 0 else LANGUAGES[::-1]):
            samples["runtime"][lang].append(projects[lang].run(n, expected))

    medians = {metric: {lang: statistics.median(times) / 1e6 for lang, times in rows.items()}
               for metric, rows in samples.items()}
    return {"inputs_and_outputs": inputs, "samples_ns": samples, "median_ms": medians,
            "warm_test_counts": tests}


def verify(root, tools):
    projects, checks = {}, {}
    for case in ("parity", *WORKLOADS):
        count = 5 if case == "parity" else 1
        validate_fixture(case)
        projects[case], checks[case] = {}, {}
        for lang in LANGUAGES:
            p = Project(root / case / lang, case, lang, tools)
            projects[case][lang] = p
            p.call("check")
            p.build()
            counts, _ = p.tests(count)
            require(counts["executed"] == count, f"{lang} used cached tests in a fresh project")
            checks[case][lang] = {"tests": counts, "bytes": p.binary.stat().st_size}
            if case == "parity":
                checks[case][lang].update(verify_parity(p))
            else:
                oracle, base, probes, _ = WORKLOADS[case]
                for n in [*probes, base]:
                    p.run(n, oracle(n))
                if case == "player":
                    checks[case][lang]["rejected"] = verify_player(p)
    return projects, checks


def metadata(tools):
    def output(*args):
        return subprocess.check_output(args, cwd=HERE, text=True).splitlines()[0]

    versions = {lang: output(tool, "version" if lang == "scythe" else "--version")
                for lang, tool in tools.items()}
    system = {"os": platform.system(), "arch": platform.machine(), "cpu": platform.processor()}
    cpuinfo = Path("/proc/cpuinfo")
    if cpuinfo.exists():
        for line in cpuinfo.read_text().splitlines():
            if line.startswith("model name"):
                system["cpu"] = line.split(":", 1)[-1].strip()
                break
    return {"commit": output("git", "rev-parse", "HEAD"),
            "dirty": bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=HERE)),
            "system": system, "versions": versions,
            "sha256": digests(tools)}


def digests(tools):
    hashes = {}
    fixtures = [file for file in HERE.iterdir() if file.suffix in (".scy", ".blood")]
    for key, path in {**tools, **{f.name: f for f in fixtures}}.items():
        with path.open("rb") as stream:
            hashes[key] = hashlib.file_digest(stream, "sha256").hexdigest()
    return hashes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scythe", default=str(HERE.parent / "target/release/scythe"))
    parser.add_argument("--blood", default="blood")
    parser.add_argument("--clang", default="clang")
    parser.add_argument("--runs", type=int, default=6, help="even paired sample count (at least six)")
    parser.add_argument("--runtime-runs", type=int, help="optional larger sample count for binaries")
    parser.add_argument("--verify-only", action="store_true")
    parser.add_argument("--json", action="store_true", help="print all samples as JSON")
    args = parser.parse_args()
    if args.runs < 6 or args.runs % 2:
        parser.error("--runs must be even and at least six")
    if args.runtime_runs is None:
        args.runtime_runs = args.runs
    if args.runtime_runs < args.runs or args.runtime_runs % 2:
        parser.error("--runtime-runs must be even and at least --runs")
    tools = {key: executable(getattr(args, key)) for key in (*LANGUAGES, "clang")}
    report = metadata(tools)
    with tempfile.TemporaryDirectory(prefix="scythe-pairs-") as work:
        projects, report["verified"] = verify(Path(work), tools)
        if not args.verify_only:
            report["measurements"] = {
                case: compare(case, projects[case], tools, args.runs, args.runtime_runs)
                for case in WORKLOADS
            }
    require(digests(tools) == report["sha256"], "a tool or fixture changed during comparison")
    if args.json:
        print(json.dumps(report, indent=2))
        return
    print(" | ".join(report["versions"].values()))
    for lang in LANGUAGES:
        tests = sum(fixture[lang]["tests"]["passed"] for fixture in report["verified"].values())
        parity = report["verified"]["parity"][lang]
        rejected = sum(len(fixture[lang].get("rejected", {}))
                       for fixture in report["verified"].values())
        print(f"{lang}: {tests} passing tests, {len(parity['traps'])} expected traps,"
              f" {rejected} invalid inputs rejected")
        print("  " + ", ".join(f"{name}: {state}" for name, state in parity["repairs"].items()))
    for case, values in report.get("measurements", {}).items():
        print(f"\n{case:<16} {'Scythe (ms)':>14} {'Blood (ms)':>14}  pairs")
        for name, times in values["median_ms"].items():
            print(f"{name:<16} {times['scythe']:14.3f} {times['blood']:14.3f}"
                  f" {len(values['samples_ns'][name]['blood']):>6}")
        for lang, counts in values["warm_test_counts"].items():
            print(f"  {lang} timed tests ran {sum(r['executed'] for r in counts)}, "
                  f"cached {sum(r['cached'] for r in counts)}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Comparison stopped: {error}")
