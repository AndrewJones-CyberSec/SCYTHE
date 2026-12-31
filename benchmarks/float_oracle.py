#!/usr/bin/env python3
"""Compare Scythe's f32 and f64 results with separately compiled C11 on Linux.

Build with cargo build --locked --release. Supply a C compiler (GCC or Clang)
and Clang 16+ on PATH, or choose executables explicitly. Run from the repo root.

    python3 benchmarks/float_oracle.py --seed 15123
    python3 benchmarks/float_oracle.py --scythe target/debug/scythe --cc gcc --clang clang
    python3 benchmarks/float_oracle.py --seed 15123 --emit inputs

Use --emit c, --emit scythe or --emit inputs with the same seed to reproduce
a mismatch. The test compares exact bits, including signed zero, after parsing
Scythe's decimal output. All NaNs must print as nan. Generated files live in
a temporary directory. These are correctness checks, not timing samples.
"""

import argparse
import math
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
from compare import HERE, executable, invoke, require


# Each pair is a Scythe expression and its C equivalent. The C standard leaves
# signed-zero ties to the implementation, so encode Scythe's rule explicitly.
VALUES = [
    ("x + y", "x + y"),
    ("x - y", "x - y"),
    ("x * y", "x * y"),
    ("x / y", "x / y"),
    ("x % y", "fmod{s}(x, y)"),
    ("sqrt(x)", "sqrt{s}(x)"),
    ("abs(x)", "fabs{s}(x)"),
    ("min(x, y)", "x == 0 && y == 0 ? (signbit(x) || signbit(y) ? -0.0 : 0.0) : fmin{s}(x, y)"),
    ("max(x, y)", "x == 0 && y == 0 ? (signbit(x) && signbit(y) ? -0.0 : 0.0) : fmax{s}(x, y)"),
    ("-x", "-x"),
]
FLAGS = [(f"x {op} y", f"x {op} y") for op in ("==", "!=", "<", "<=", ">", ">=")]
FLAGS += [("is_finite(x)", "isfinite(x)"), ("is_nan(x)", "isnan(x)")]
WIDTHS = (("f64", "double", "d"), ("f32", "float", "f"))


def inputs(seed):
    rng = random.Random(seed)

    def finite(fmt):
        size = struct.calcsize(fmt)
        while True:
            bits = rng.getrandbits(8 * size).to_bytes(size, "big")
            value, = struct.unpack(">" + fmt, bits)
            if math.isfinite(value):
                return value

    def special():
        return rng.choice([-1, 1]) * rng.choice([
            0.0, 1.0, 2.0, 0.1, 5e-324, 2.0**-126, 2.0**-1022,
            sys.float_info.max, 3.4028234663852886e38, 2.0**-149, 2.0**63, 1e-307,
        ])

    pairs = [(special(), special()) for _ in range(256)]
    for _, _, fmt in WIDTHS:
        pairs.extend((finite(fmt), finite(fmt)) for _ in range(512))
    pairs.extend((x, y) for x in (0.0, -0.0) for y in (0.0, -0.0))
    return pairs


def scythe_source():
    lines = []
    for width, _, _ in WIDTHS:
        lines.append(f"fn emit_{width}(x: {width}, y: {width}) {{")
        lines.extend(f"    print({expr})" for expr, _ in VALUES + FLAGS)
        lines.append("}")
    return "\n".join(lines) + """
fn main() {
    let count = read_int()
    for i in 0..count {
        let x = read_float()
        let y = read_float()
        emit_f64(x, y)
        emit_f32(f32(x), f32(y))
    }
}
"""


def c_source():
    # Avoid an out-of-range C cast. Halfway from FLT_MAX to 2^128, rounding
    # to nearest (ties to even) starts overflowing to infinity.
    lines = ["""
#include <math.h>
#include <stdio.h>
#include <float.h>
_Static_assert(FLT_RADIX == 2 && FLT_MANT_DIG == 24 && DBL_MANT_DIG == 53,
               "requires IEEE binary32 and binary64");

static float narrow(double x) {
    if (fabs(x) >= 0x1.ffffffp+127) return signbit(x) ? -INFINITY : INFINITY;
    if (fabs(x) > FLT_MAX) return signbit(x) ? -FLT_MAX : FLT_MAX;
    return (float)x;
}
"""]
    for width, ctype, _ in WIDTHS:
        lines.append(f"static void emit_{width}({ctype} x, {ctype} y) {{")
        for _, template in VALUES:
            expr = template.format(s="f" if width == "f32" else "")
            lines.append(f'    printf("%a\\n", (double)({ctype})({expr}));')
        for _, expr in FLAGS:
            lines.append(f'    puts(({expr}) ? "true" : "false");')
        lines.append("}")
    return "\n".join(lines) + """
int main(void) {
    int count;
    if (scanf("%d", &count) != 1) return 2;
    for (int i = 0; i < count; i++) {
        double x, y;
        if (scanf("%lf%lf", &x, &y) != 2) return 2;
        emit_f64(x, y);
        emit_f32(narrow(x), narrow(y));
    }
    return 0;
}
"""


def compare(mode, pairs, oracle, actual):
    cases = [(width, fmt, expr, number)
             for width, _, fmt in WIDTHS
             for number, group in ((True, VALUES), (False, FLAGS))
             for expr, _ in group]
    count = len(cases) * len(pairs)
    require(len(oracle) == count, f"C emitted {len(oracle)} answers, expected {count}")
    require(len(actual) == count, f"{mode} emitted {len(actual)} answers, expected {count}")
    for i, (reference, result) in enumerate(zip(oracle, actual)):
        row, column = divmod(i, len(cases))
        width, fmt, expr, numeric = cases[column]
        matches = reference == result
        if numeric:
            expected = float.fromhex(reference)
            if math.isnan(expected):
                matches = result == "nan"
            else:
                try:
                    matches = struct.pack(fmt, expected) == struct.pack(fmt, float(result))
                except (ValueError, OverflowError):
                    matches = False
        if not matches:
            raise ValueError(f"{mode} pair {row} {pairs[row]} {width} {expr}: "
                             f"C returned {reference}, Scythe returned {result}")
    print(f"{mode} matched all {count} results")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--seed", type=int, default=15123)
    parser.add_argument("--scythe", default=str(HERE.parent / "target/release/scythe"))
    parser.add_argument("--cc", default="cc")
    parser.add_argument("--clang", default=os.environ.get("SCYTHE_CLANG", "clang"))
    parser.add_argument("--emit", choices=["c", "scythe", "inputs"])
    args = parser.parse_args()
    pairs = inputs(args.seed)
    data = f"{len(pairs)}\n" + "".join(f"{x:.17g} {y:.17g}\n" for x, y in pairs)
    if args.emit:
        print({"c": c_source(), "scythe": scythe_source(), "inputs": data}[args.emit], end="")
        return
    scythe, cc, clang = map(executable, [args.scythe, args.cc, args.clang])
    env = dict(os.environ, LC_ALL="C", SCYTHE_CLANG=str(clang))
    with tempfile.TemporaryDirectory(prefix="scythe-float-") as tmp:
        root = Path(tmp)
        for tool in (scythe, cc, clang):
            version, _ = invoke([tool, "--version"], root, env)
            print(version.stdout.decode().splitlines()[0])
        print(f"Seed {args.seed} generated {len(pairs)} input pairs")
        (root / "oracle.c").write_text(c_source(), encoding="utf-8")
        (root / "check.scy").write_text(scythe_source(), encoding="utf-8")
        invoke([cc, "-std=c11", "-O2", "-fno-fast-math", "-ffp-contract=off",
                "oracle.c", "-lm", "-o", "oracle"], root, env)
        reference, _ = invoke([root / "oracle"], root, env, stdin=data.encode())
        for mode, flags in (("development", []), ("release", ["--release"])):
            proc, _ = invoke([scythe, "run", "check.scy", *flags], root, env, stdin=data.encode())
            compare(mode, pairs, reference.stdout.decode().splitlines(), proc.stdout.decode().splitlines())


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Float oracle failed: {error}")
