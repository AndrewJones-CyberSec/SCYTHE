"""Validate a compare.py JSON report and render paired timing tables."""
import argparse
import json
import statistics
from pathlib import Path

from compare import LANGUAGES, WORKLOADS, require


def summarize(report):
    require(not report["dirty"], "use a committed compiler for recorded comparisons")
    require(report["system"]["os"] == "Linux" and report["system"]["arch"] == "x86_64",
            "this report format describes Linux x64")
    parts = [
        "# Scythe and Blood on Linux x64",
        "",
        f"Measured [`{report['commit'][:7]}`](https://github.com/AndrewJones-CyberSec/SCYTHE/commit/{report['commit']}) "
        f"on {report['system']['cpu']}.",
        f"Tools were {report['versions']['scythe']}, {report['versions']['blood']}",
        f"and {report['versions']['clang']}.",
        "",
        "The [method](README.md) describes the checked fixtures, flags and inputs.",
        "Each cell shows the median in milliseconds and the middle 50% of",
        "the samples in brackets. Both tools ran each input in alternating order.",
        "The last column counts paired runs in which Scythe finished first.",
        "Measurements include process launch and console I/O. Small differences",
        "on this shared machine may reflect scheduling and CPU frequency.",
        "",
    ]
    results = report["measurements"]
    require(set(results) == set(WORKLOADS), "incomplete workload set")
    require(set(report["verified"]) == set(WORKLOADS) | {"parity"}, "incomplete verification")
    require(len({len(row["long_inputs_and_outputs"]) for row in results.values()}) == 1,
            "inconsistent long runs")
    for language in LANGUAGES:
        checks = [row[language] for row in report["verified"].values()]
        require(all(c["tests"]["failed"] == 0 and c["tests"]["passed"] > 0 for c in checks), "unexpected failed tests")
    for case, row in results.items():
        oracle, base, _, _ = WORKLOADS[case]
        for mode, series in [("runtime", "inputs_and_outputs"), ("long_runtime", "long_inputs_and_outputs")]:
            inputs = row[series]
            if not inputs:
                require(mode == "long_runtime", "missing standard run")
                continue
            count = len(inputs)
            require(count % 2 == 0 and count >= 6, "insufficient pairs")
            for i in range(0, count, 2):
                n, expected = inputs[i]
                start = base * (10 if mode == "long_runtime" else 1)
                require(n == start + i // 2 * 101 and oracle(n) == expected,
                        f"reference mismatch in {case} at input {n}")
                require(inputs[i] == inputs[i+1], "different input between orders")
            for lang in LANGUAGES:
                require(len(row["samples_ns"][mode][lang]) == count, "missing sample")
    for metric, title in [
        ("runtime", "Native execution"),
        ("long_runtime", "Native execution with ten times the base input"),
        ("build", "Fresh release build through linking"),
        ("first_test", "First test after a fresh build"),
        ("check", "Unchanged check"),
        ("edit_check", "Check after a one-line edit"),
        ("warm_test", "Warm test after restoring the original source"),
    ]:
        if metric == "long_runtime" and not results["game"]["long_inputs_and_outputs"]:
            continue
        parts.extend([f"## {title}", "", "| Program | Scythe (ms) | Blood (ms) | Scythe first |",
                      "| --- | ---: | ---: | ---: |"])
        for case, row in results.items():
            samples = row["samples_ns"][metric]
            a, b = (samples[lang] for lang in LANGUAGES)
            require(len(a) == len(b) and len(a) >= 6 and len(a) % 2 == 0, "bad pair count")
            cells = []
            for lang in LANGUAGES:
                series = samples[lang]
                require(all(n > 0 for n in series), "nonpositive duration")
                median = statistics.median(series) / 1e6
                require(median == row["median_ms"][metric][lang], "inconsistent median")
                require(row["range_ms"][metric][lang] == [min(series)/1e6, max(series)/1e6],
                        "inconsistent range")
                q1, _, q3 = statistics.quantiles(series, n=4)
                cells.append(f"{median:.2f} [{q1/1e6:.2f}–{q3/1e6:.2f}]")
            wins = sum(x < y for x, y in zip(a, b))
            parts.append(f"| {case} | {cells[0]} | {cells[1]} | {wins}/{len(a)} |")
        parts.append("")
    for language in LANGUAGES:
        for row in results.values():
            require(len(row["warm_test_counts"][language]) == len(row["samples_ns"]["warm_test"][language]),
                    "missing warm test verdict")
        verdicts = [counts for row in results.values() for counts in row["warm_test_counts"][language]]
        cached = sum(c["cached"] for c in verdicts)
        executed = sum(c["executed"] for c in verdicts)
        require(cached + executed == len(verdicts), "unexpected warm verdict count")
        parts.append(f"- {language.capitalize()} reused {cached} passing results and executed {executed} tests.")
    parts.extend([
        "",
        "Scythe checks a single file, links a small embedded runtime and has",
        "a limited value model. Blood also maintains project state and checks",
        "ownership. These CLI times include those differences. A cached result",
        "measures the cost of reuse. An executed test also includes code generation",
        "and running the assertion. These programs cannot predict performance",
        "in a large project or a different game.",
        "",
        "See [the Player investigation](PLAYER_UNROLL.md) for assembly and a",
        "controlled two-update loop experiment. See [the language comparisons](../docs/blood.md)",
        "for rejected inputs, runtime traps and repair outcomes.",
    ])
    return "\n".join(parts)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    print(summarize(json.loads(parser.parse_args().report.read_text(encoding="utf-8"))))
