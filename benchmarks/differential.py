#!/usr/bin/env python3
"""Cross-check generated Scythe and Blood programs with independent integer answers.

Follow benchmarks/README.md to install the tools and then run
    python3 benchmarks/differential.py --seed 2027
Use --emit scythe or --emit blood with the same seed to inspect a failure.
All generated sources and executables live in temporary directories.
"""

import argparse
import operator
from pathlib import Path
import random
import subprocess
import sys
import tempfile
from typing import NamedTuple

sys.dont_write_bytecode = True  # Keep a direct invocation from dirtying benchmarks/.
from compare import HERE, LANGUAGES, Project, executable, invoke, metadata, require


INPUTS = (-37, -12, -7, -3, -2, -1, 0, 1, 2, 3, 7, 13, 37)
WIDTH = 24


def quotient(a, b):
    # Python // rounds toward minus infinity. Both languages truncate toward zero.
    magnitude = abs(a) // abs(b)
    return -magnitude if (a < 0) != (b < 0) else magnitude


def remainder(a, b):
    return a - quotient(a, b) * b


class Expr(NamedTuple):
    source: str
    values: tuple


def combine(template, operation, *args):
    text = template.format(*(arg.source for arg in args))
    values = tuple(operation(*row) for row in zip(*(arg.values for arg in args)))
    require(all(-(2**63) <= n < 2**63 for n in values), f"oracle overflow in {text}")
    return Expr(text, values)


def cases(seed):
    """Produce typed source and answers together, without evaluating source as Python."""
    rng = random.Random(seed)
    x = Expr("x", INPUTS)
    y = Expr("y", tuple(7 - n for n in INPUTS))
    z = Expr("z", tuple(remainder(3 * n - 1, 13) for n in INPUTS))
    variables = [x, y, z]

    def integer(depth):
        if not depth:
            return rng.choice(variables)
        op, fn = rng.choice([("+", operator.add), ("-", operator.sub), ("*", operator.mul),
                             ("/", quotient), ("%", remainder)])
        a, b = integer(depth - 1), integer(depth - 1)
        if op in "/%":
            # Odd nonzero divisor of either sign, including for a zero input.
            b = combine("({} % 11 * 2 + 1)", lambda n: remainder(n, 11) * 2 + 1, b)
        if rng.randrange(4) == 0:
            a = combine("(-{})", operator.neg, a)
        return combine("({} " + op + " {})", fn, a, b)

    def comparison():
        op, fn = rng.choice([("==", operator.eq), ("!=", operator.ne), ("<", operator.lt),
                             ("<=", operator.le), (">", operator.gt), (">=", operator.ge)])
        return combine("({} " + op + " {})", fn, integer(1), integer(1))

    unique = {}

    def add(expr):
        if len(set(expr.values)) > 1:
            unique[expr.source] = expr

    for _ in range(96):
        add(integer(3))
        add(combine("({} - {} * {} + {})", lambda a, b, c, d: a - b * c + d,
                    integer(1), integer(1), integer(1), integer(1)))
        add(combine("flag({} || {} && !{})", lambda a, b, c: int(a or (b and not c)),
                    comparison(), comparison(), comparison()))
        add(combine("flag(!({} || {}) && {} || {})", lambda a, b, c, d: int(not (a or b) and c or d),
                    comparison(), comparison(), comparison(), comparison()))

    for n in INPUTS:
        divisor = combine("({} - {})", operator.sub, x, Expr(str(n), (n,) * len(INPUTS)))
        add(combine("flag({0} == 0 || 37 / {0} > 3)", lambda d: int(d == 0 or quotient(37, d) > 3),
                    divisor))
        add(combine("flag({0} != 0 && -37 % {0} < 0)", lambda d: int(d != 0 and remainder(-37, d) < 0),
                    divisor))

    for a in variables:
        add(combine("triangle({})", lambda n: max(n, 0) * (n + 1) // 2, a))
        add(combine("frozen({})", lambda n: sum(range(n)) + min(n, 0), a))
        add(combine('flag(badge({}) == "été 🌙")', lambda n: int(n < 0), a))
        add(combine(r'flag(badge({}) == "zero\nline")', lambda n: int(n == 0), a))
        for b in variables:
            add(combine("mutate({}, {})", lambda p, q: remainder(quotient(3 * p + q, -5), 7) - q,
                        a, b))
            add(combine("({} / -3 % 7 * {})", lambda p, q: remainder(quotient(p, -3), 7) * q,
                        a, b))
            add(combine("walk({}, {})", lambda n, bias: bias + sum(
                2 * i + 2 for i in range(1, min(n, 17) + 1) if i % 3), a, b))
            add(combine("flag(badge({}) == badge({}))",
                        lambda u, v: int((u < 0, u == 0) == (v < 0, v == 0)), a, b))
    add(combine("terminal({})", lambda n: 1 + (n * n) % 3, x))
    edge = combine("boundary({})", lambda n: -(2**63) - n if n <= 0 else 2**63 - n, x)
    add(edge)
    add(combine("({} / -3)", lambda n: quotient(n, -3), edge))
    add(combine("({} % -4294967297)", lambda n: remainder(n, -4294967297), edge))
    # The guard must prevent MIN % -1 and MAX + x from trapping.
    add(combine("flag({} != 0 && {} % -1 == 0)",
                lambda n, value: int(n != 0 and remainder(value, -1) == 0), x, edge))
    add(combine("flag({0} < 0 && 9223372036854775807 + {0} >= 9223372036854775800)",
                lambda n: int(-7 <= n < 0), x))
    return list(unique.values())


HELPERS = r'''
fn flag(condition: bool) -> int {
    if condition { return 1 }
    return 0
}

fn triangle(n: int) -> int {
    if n <= 0 { return 0 }
    return n + triangle(n - 1)
}

fn mutate(n: int, adjustment: int) -> int {
    let value = n
    value *= 3
    value += adjustment
    value /= -5
    value %= 7
    value -= adjustment
    return value
}

fn frozen(n: int) -> int {
    let limit = n
    let total: int = 0
    for i in 0..limit {
        total += i
        limit -= 1
    }
    return total + limit
}

fn boundary(n: int) -> int {
    if n <= 0 { return (-9223372036854775807 - 1) - n }
    return 9223372036854775807 - n + 1
}

fn badge(n: int) -> str {
    if n < 0 { return "été 🌙" }
    if n == 0 { return "zero\nline" }
    return "sun"
}

fn walk(n: int, bias: int) -> int {
    let total = bias
    let i: int = 0
    let two: int = 2
    while i < n {
        i += 1
        if i % 3 == 0 { continue }
        if i > 17 { break }
        for j in 0..=two {
            if j == 1 { continue }
            total += i + j
        }
    }
    return total
}

fn terminal(n: int) -> int {
    let high: int = 9223372036854775807
    let low = high - n * n % 3
    let count: int = 0
    for i in low..=high {
        count += 1
        if i == high { continue }
    }
    return count
}
'''


def source(expressions, lang):
    """Share every function body and adapt only type names, visibility and I/O."""
    args = "(index: int, x: int, y: int, z: int) -> int {"
    lines = [HELPERS]
    dispatch = ["fn evaluate" + args]
    for start in range(0, len(expressions), WIDTH):
        name = f"chunk_{start}"
        dispatch.append(f"    if index < {start + WIDTH} {{ return {name}(index, x, y, z) }}")
        lines.append(f"fn {name}" + args)
        for i, expr in enumerate(expressions[start:start + WIDTH], start):
            lines.append(f"    if index == {i} {{ return {expr.source} }}")
        lines.extend(["    return 0", "}", ""])
    lines.extend(dispatch + ["    return 0", "}", ""])
    if lang == "blood":
        lines = ["namespace twins"] + [
            line.replace("fn ", "priv fn ").replace(": int", ": i64").replace("-> int", "-> i64")
            for line in lines
        ]
        lines.extend([
            "pub fn main() needs { std.sys.Stdio } fails { std.sys.IoError, std.Malformed, std.Overflow } {",
            "    let input = std.sys.Stdio.read_all_bytes(64)?.to_str()?",
            "    let x = std.num.parse_i64(input.trim())?",
            "    let index: i64 = 0",
        ])
        output = r'        std.sys.Stdio.write_out("$result\n")?'
    else:
        lines.extend(["fn main() {", "    let x = read_int()", "    let index: int = 0"])
        output = "        print(result)"
    lines.extend(["    let y = 7 - x", "    let z = (3 * x - 1) % 13",
                  f"    while index < {len(expressions)} {{",
                  "        let result = evaluate(index, x, y, z)",
                  output, "        index += 1", "    }", "}", ""])
    return "\n".join(lines)


def check(project, expressions, release):
    if release:
        project.build()
        binary = project.binary
    else:
        binary = project.root / "dev"
        args = ["--dev", "--offline"] if project.lang == "blood" else [project.file.name]
        invoke([project.compiler, "build", *args, "-o", binary.name], project.root, project.env)
    for column, n in enumerate(INPUTS):
        proc, _ = invoke([binary], project.root, project.env, stdin=f"{n}\n".encode(), status=None)
        lines = proc.stdout.splitlines()
        where = f"{project.lang} {binary.name} input {n}"
        if proc.returncode or proc.stderr:
            row = expressions[len(lines)].source if len(lines) < len(expressions) else "end"
            raise ValueError(f"{where} near {row}: exit {proc.returncode}, {proc.stderr[:600]!r}")
        require(len(lines) == len(expressions), f"{where} emitted {len(lines)} answers")
        for i, (actual, expr) in enumerate(zip(lines, expressions)):
            expected = str(expr.values[column]).encode()
            require(actual == expected,
                    f"{where}, case {i} {expr.source}: expected {expected!r}, got {actual!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=2027)
    parser.add_argument("--emit", choices=LANGUAGES, help="print one generated source to reproduce a failure")
    parser.add_argument("--scythe", default=str(HERE.parent / "target/release/scythe"))
    parser.add_argument("--blood", default="blood")
    parser.add_argument("--clang", default="clang")
    args = parser.parse_args()
    expressions = cases(args.seed)
    require(expressions, "no expressions generated")
    if args.emit:
        print(source(expressions, args.emit), end="")
        return
    tools = {key: executable(getattr(args, key)) for key in (*LANGUAGES, "clang")}
    print(" | ".join(metadata(tools)["versions"].values()), flush=True)
    print(f"Seed {args.seed} generated {len(expressions)} cases × {len(INPUTS)} inputs", flush=True)
    with tempfile.TemporaryDirectory(prefix="scythe-diff-") as tmp:
        for lang in LANGUAGES:
            project = Project(Path(tmp) / lang, "parity", lang, tools)
            project.write(source(expressions, lang))
            project.call("check")
            for release in (False, True):
                check(project, expressions, release)
                mode = "release" if release else "development"
                print(f"{lang} {mode} passed {len(expressions) * len(INPUTS)} outputs", flush=True)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Differential check failed: {error}")
