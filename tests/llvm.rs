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
