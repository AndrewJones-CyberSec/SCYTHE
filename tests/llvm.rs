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

fn run_binary(f: &Fixture, name: &str, input: &str) -> Output {
    let mut program = Command::new(f.dir.join(name))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    program
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    program.wait_with_output().unwrap()
}

fn arithmetic(f: &Fixture, operation: i64, a: i64, b: i64) -> Output {
    run_binary(f, "arithmetic", &format!("{operation} {a} {b}\n"))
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

#[test]
fn constructor_fields_evaluate_in_source_order_and_return_in_declared_layout() {
    run_both(
        r#"
        struct Stats { score: int, alive: bool, name: str }
        fn text() -> str { print("name"); return "Ada" }
        fn value(n: int) -> int { print("score"); return n }
        fn ready() -> bool { print("alive"); return true }
        fn new_stats(n: int) -> Stats {
            return Stats { name: text(), score: value(n), alive: ready() }
        }
        fn copy_with_bonus(p: Stats) -> Stats {
            let copy = p
            copy.score += 5
            copy.name = "Grace"
            copy.alive = false
            return copy
        }
        fn main() {
            let p = new_stats(read_int())
            print(p.score)
            print(p.name)
            print(p.alive)
            print(copy_with_bonus(p).score)
            print(copy_with_bonus(p).name)
            print(copy_with_bonus(p).alive)
            print(p.score)
            print(p.name)
            print(p.alive)
        }"#,
        "37\n",
        "name\nscore\nalive\n37\nAda\ntrue\n42\nGrace\nfalse\n37\nAda\ntrue\n",
    );
}

#[test]
fn mutable_struct_borrows_forward_the_original_slot_and_allow_replacement() {
    run_both(
        r#"
        struct Player {
            name: str
            health: int
            alive: bool
        }
        fn damage(mut p: Player, amount: int) {
            p.health = max(0, p.health - amount)
            p.alive = p.health > 0
        }
        fn tick(mut hero: Player) {
            damage(mut hero, 25)
        }
        fn reset(mut hero: Player) {
            hero = Player { alive: true, name: "Ava", health: 100 }
        }
        fn main() {
            let hero = Player { name: "Andrew", health: read_int(), alive: true }
            let saved = hero
            for i in 0..2 { tick(mut hero) }
            print(hero.health)
            print(hero.alive)
            print(saved.health)
            reset(mut hero)
            tick(mut hero)
            print(hero.name)
            print(hero.health)
            print(hero.alive)
        }"#,
        "45\n",
        "0\nfalse\n45\nAva\n75\ntrue\n",
    );
}

#[test]
fn mutable_scalar_borrows_use_distinct_slots() {
    run_both(
        r#"
        fn swap(mut a: int, mut b: int) {
            let tmp = a
            a = b
            b = tmp
        }
        fn update(mut name: str, mut alive: bool) {
            alive = !alive
            name = "updated"
        }
        fn main() {
            let a = 9
            let b = 4
            swap(mut a, mut b)
            print(a)
            print(b)
            let name = "before"
            let alive = false
            update(mut name, mut alive)
            print(name)
            print(alive)
        }"#,
        "",
        "4\n9\nupdated\ntrue\n",
    );
}

#[test]
fn two_mutable_arguments_cannot_borrow_the_same_slot() {
    let f = Fixture::new(
        r#"
        struct Player { health: int }
        fn transfer(mut a: Player, mut b: Player) {
            a.health -= 1
            b.health += 1
        }
        fn main() {
            let hero = Player { health: 100 }
            transfer(mut hero, mut hero)
        }"#,
    );
    let result = f.cli("check", &["--json"]);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "E0704", "{report}");
    assert_eq!(report["diagnostics"][0]["span"]["line"], 9, "{report}");
}

#[test]
fn reaper_tracks_calls_in_constructors_field_assignments_and_field_reads() {
    let f = Fixture::new(
        r#"
        struct Player { hp: int, ready: bool }
        fn ready(n: int) -> bool { return n >= 10 }
        fn spawn() -> Player { return Player { hp: 10, ready: raedy(10) } }
        fn damage(mut p: Player) { p.hp = mxa(0, p.hp - 9) }
        fn active() -> bool { return spwan().ready }
        test "active" { assert active() }
        test "hit" { let hero = spawn(); damage(mut hero); assert hero.hp == 1 }
        "#,
    );
    let preview = success(f.cli("repair", &["--json"]));
    let report: serde_json::Value = serde_json::from_str(&preview).unwrap();
    assert_eq!(report["verified"], true, "{report}");
    for (before, tests) in [
        ("raedy", vec!["active", "hit"]),
        ("mxa", vec!["hit"]),
        ("spwan", vec!["active"]),
    ] {
        let edit = report["edits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["before"] == before)
            .unwrap();
        assert_eq!(edit["exercised_by"], serde_json::json!(tests));
    }
}

#[test]
fn floats_keep_their_width_through_arithmetic_calls_and_borrowed_fields() {
    run_both(
        r#"
        struct Motion { pos: float, speed: f32 }
        fn advance(mut motion: Motion, dt: f64) {
            motion.pos += f64(motion.speed) * dt
            motion.speed -= 0.25f32
        }
        fn main() {
            let x = read_float()
            let f = f32(x)
            assert x + 2.5 == -10.0 && f + 2.5f32 == -10.0f32
            assert x - 1.5 == -14.0 && f - 1.5f32 == -14.0f32
            assert x / 2.0 == -6.25 && f / 2.0f32 == -6.25f32
            assert x % 4.0 == -0.5 && f % 4.0f32 == -0.5f32
            assert sqrt(abs(f * 2.0f32)) == 5.0f32
            assert sqrt(abs(x * 2.0)) == 5.0
            assert f32(16777217) == 16777216.0f32
            assert float(16777217) == 16777217.0
            assert f64(f32(0.1)) != 0.1
            assert f32(f64(0.1f32)) == 0.1f32
            assert int(x) == -12 && int(f) == -12
            let motion = Motion { speed: f, pos: 15.0 }
            advance(mut motion, 0.5)
            print(motion.pos)
            print(motion.speed)
        }"#,
        "-1.25E+1\n",
        "8.75\n-12.75\n",
    );
}

#[test]
fn ieee_comparisons_special_values_and_signed_zero_ties() {
    for width in ["f32", "f64"] {
        let src = format!(
            r#"
            fn main() {{
                let zero = {width}(read_float())
                let one = {width}(1)
                let inf = one / zero
                let nan = zero / zero
                assert is_finite(zero) && is_finite(one)
                assert inf > one && -inf < zero && !is_finite(-inf)
                assert !is_nan(inf) && is_nan(nan) && !is_finite(nan)
                assert nan != nan && !(nan == nan)
                assert !(nan <= zero) && !(zero > nan) && !(nan >= one) && !(one < nan)
                assert is_nan(sqrt(-one)) && is_nan(one % zero)
                assert min(nan, one) == one && min(one, nan) == one
                assert max(nan, one) == one && max(one, nan) == one
                assert is_nan(min(nan, nan)) && is_nan(max(nan, nan))
                assert one / min(zero, -zero) == -inf
                assert one / min(-zero, zero) == -inf
                assert one / max(zero, -zero) == inf
                assert one / max(-zero, zero) == inf
                assert one / abs(-zero) == inf
                print(-zero)
                print(nan)
                print(sqrt(-one))
            }}"#
        );
        run_both(&src, "0\n", "-0\nnan\nnan\n");
    }
}

#[test]
fn float_to_int_accepts_the_lower_bound_and_traps_outside_the_half_open_range() {
    let f = Fixture::new(
        "fn main() {
            let op = read_int()
            let x = read_float()
            if op == 1 { print(int(x)) }
            if op == 2 { print(int(f32(x))) }
            if op == 3 { print(int(1.0 / x)) }
            if op == 4 { print(int(f32(x / x))) }
        }",
    );
    for flags in [&["-o", "cast"][..], &["-o", "cast", "--release"][..]] {
        success(f.cli("build", flags));
        for (input, expected) in [
            ("1 -9223372036854775808", i64::MIN),
            ("2 -9223372036854775808", i64::MIN),
            ("1 9223372036854774784", 9223372036854774784),
            ("2 9223371487098961920", 9223371487098961920),
            ("1 -0.999", 0),
            ("2 1.999", 1),
        ] {
            assert_eq!(
                success(run_binary(&f, "cast", input)),
                format!("{expected}\n")
            );
        }
        for (input, line) in [
            ("1 -9223372036854777856", 4),
            ("1 9223372036854775808", 4),
            ("2 -9223373136366403584", 5),
            ("2 9223372036854775808", 5),
            ("2 1e100", 5),
            ("3 0", 6),
            ("3 -0", 6),
            ("4 0", 7),
        ] {
            let result = run_binary(&f, "cast", input);
            assert_eq!(result.status.code(), Some(1), "{input}: {result:?}");
            assert!(result.stdout.is_empty());
            assert_eq!(String::from_utf8(result.stderr).unwrap(), format!("runtime error on line {line}: cannot convert a non-finite or out-of-range float to int\n"));
        }
    }
}

#[test]
fn read_float_requires_a_whole_finite_decimal_token_and_prints_round_trip_digits() {
    let f = Fixture::new("fn main() { let x = read_float(); print(x); print(f32(x)) }");
    for flags in [&["-o", "decimal"][..], &["-o", "decimal", "--release"][..]] {
        success(f.cli("build", flags));
        for input in [
            "",
            ".",
            "+",
            "e3",
            "0x10",
            "NaN",
            "-Infinity",
            "0.5f",
            "1.3.5",
            "1E-",
            "3\0",
            "3e309",
            "1e-999",
            "-.1e-500",
            &"0".repeat(256),
        ] {
            let result = run_binary(&f, "decimal", input);
            assert_eq!(result.status.code(), Some(1), "{input}: {result:?}");
            assert!(result.stdout.is_empty());
            assert!(String::from_utf8_lossy(&result.stderr).contains("float"));
        }
        for input in [
            "0.1",
            "-0",
            "-0e-900",
            "5.",
            "+.125E+2",
            "5e-324",
            "1e-45",
            "1.7976931348623157e308",
            "2.2250738585072014e-308",
            "1.0000000000000002",
            &"0".repeat(255),
        ] {
            let got = success(run_binary(&f, "decimal", input));
            let mut lines = got.lines();
            let value = input.parse::<f64>().unwrap();
            let wide = lines.next().unwrap().parse::<f64>().unwrap();
            let narrow = lines.next().unwrap().parse::<f32>().unwrap();
            assert_eq!(wide.to_bits(), value.to_bits(), "{input} -> {wide}");
            assert_eq!(
                narrow.to_bits(),
                (value as f32).to_bits(),
                "{input} -> {narrow}"
            );
            assert_eq!(lines.next(), None);
        }
    }
}
