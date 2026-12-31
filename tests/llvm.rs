//! Exercise emitted machine code in both development and release builds.
mod common;
use common::{success, Fixture};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run_both(source: &str, input: &str, expected: &str) {
    let f = Fixture::new(source);
    for options in [&[][..], &["--release"][..]] {
        assert_eq!(success(f.with_input("run", options, input)), expected);
    }
}

#[test]
fn branches_and_calls_evaluate_left_to_right_and_skip_dead_operands() {
    run_both(
        r#"
        fn observe(n: int) -> int { print(n); return n }
        fn difference(a: int, b: int) -> int { return a - b }
        fn main() {
            let n = read_int()
            print(difference(observe(n), observe(n + 2)))
            print(observe(10) - observe(3))
            assert n == 7 || 1 / 0 > 0
            assert !(n != 7 && observe(777) > 0)
            print(n > 0 && (n < 0 || (n + 1 == 8 && n % 3 == 1)))
            print(n < 0 || (n > 0 && n * 2 == 14))
        }"#,
        "7\n",
        "7\n9\n-2\n10\n3\n7\ntrue\ntrue\n",
    );
}

#[test]
fn ranges_capture_bounds_once_and_continue_safely_at_max() {
    run_both(
        r#"
        fn bound(n: int) -> int { print(n); return n }
        fn main() {
            let limit = 3
            let total = 0
            for i in bound(0)..bound(limit) {
                limit = 0
                let j = 0
                while j < 4 {
                    j += 1
                    if j == 1 { continue }
                    if j == 3 { break }
                    total += i
                }
                if i == 1 { continue }
                print(i)
            }
            print(total)
            for i in 4..=3 { assert false }
            for i in 7..7 { assert false }
            for i in 9223372036854775806..=9223372036854775807 {
                assert i > 0
                print(i)
                continue
            }
            for i in 0..10 { break }
        }"#,
        "",
        "0\n3\n0\n2\n3\n9223372036854775806\n9223372036854775807\n",
    );
}

#[test]
fn strings_shadowing_and_mutual_recursion_survive_optimization() {
    run_both(
        r#"
        fn main() {
            let x = "🌲 \"hi\" \\ path"
            let pass = even(read_int())
            if pass {
                let x = choose(!pass, x, "inside")
                print(x)
            }
            print(x)
            print(x == choose(pass, x, "outside"))
            print("" != x)
        }
        fn choose(flag: bool, a: str, b: str) -> str {
            if flag { return a } else { return b }
        }
        fn even(n: int) -> bool {
            if n == 0 { return true }
            return odd(n - 1)
        }
        fn odd(n: int) -> bool {
            if n == 0 { return false }
            return even(n - 1)
        }"#,
        "10\n",
        "inside\n🌲 \"hi\" \\ path\ntrue\ntrue\n",
    );
}

#[test]
fn int_main_returns_the_program_status() {
    let f = Fixture::new("fn main() -> int { print(42); return 17 }");
    let result = f.cli("run", &["--release"]);
    assert_eq!(result.status.code(), Some(17), "{result:?}");
    assert_eq!(result.stdout, b"42\n");
}

fn arithmetic(f: &Fixture, operation: i64, a: i64, b: i64) -> Output {
    let mut program = Command::new(f.dir.join("arithmetic"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(program.stdin.take().unwrap(), "{operation} {a} {b}").unwrap();
    program.wait_with_output().unwrap()
}

#[test]
fn signed_arithmetic_preserves_values_and_traps_in_both_build_modes() {
    // Use runtime input so LLVM cannot remove the exceptional cases by
    // folding constant operands. These line numbers also check source spans.
    let f = Fixture::new(
        "fn main() {
            let op = read_int()
            let a = read_int()
            let b = read_int()
            if op == 1 { print(a + b) }
            if op == 2 { print(a - b) }
            if op == 3 { print(a * b) }
            if op == 4 { print(a / b) }
            if op == 5 { print(a % b) }
            if op == 6 { print(-a) }
            if op == 7 { assert a == b }
            if op == 8 { print(min(a, b)); print(max(a, b)) }
        }",
    );
    for flags in [
        &["-o", "arithmetic"][..],
        &["-o", "arithmetic", "--release"][..],
    ] {
        success(f.cli("build", flags));
        for (op, a, b, message) in [
            (1, i64::MAX, 1, "integer overflow"),
            (2, i64::MIN, 1, "integer overflow"),
            (3, i64::MAX, 2, "integer overflow"),
            (4, i64::MIN, -1, "integer overflow"),
            (5, i64::MIN, -1, "integer overflow"),
            (4, 1, 0, "division by zero"),
            (5, 1, 0, "remainder by zero"),
            (6, i64::MIN, 0, "integer overflow"),
            (7, 1, 2, "assertion failed"),
        ] {
            let out = arithmetic(&f, op, a, b);
            assert_eq!(out.status.code(), Some(1), "{out:?}");
            assert!(out.stdout.is_empty());
            assert_eq!(
                String::from_utf8(out.stderr).unwrap(),
                format!("runtime error on line {}: {message}\n", op + 4)
            );
        }
        for (op, a, b, expected) in [
            (1, i64::MAX, 0, "9223372036854775807\n"),
            (2, i64::MIN, 0, "-9223372036854775808\n"),
            (3, i64::MIN, 1, "-9223372036854775808\n"),
            (4, -7, 3, "-2\n"),
            (5, -7, 3, "-1\n"),
            (4, 7, -3, "-2\n"),
            (5, 7, -3, "1\n"),
            (6, -1, 0, "1\n"),
            (7, 1, 1, ""),
            (
                8,
                i64::MAX,
                i64::MIN,
                "-9223372036854775808\n9223372036854775807\n",
            ),
        ] {
            assert_eq!(success(arithmetic(&f, op, a, b)), expected);
        }
    }
}
