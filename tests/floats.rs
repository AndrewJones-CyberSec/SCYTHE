mod common;
use common::{success, Fixture};
use serde_json::Value;
use std::fs;

#[test]
fn widths_are_static_and_numeric_coercions_are_explicit() {
    for bad in [
        "let value: float = 5",
        "let value: f32 = 1.0",
        "let value = 1.0f32 + 1.0",
        "let value = 1.0f32 < 2",
        "let value = 1.0 == true",
        "let value = 1.0f32; value += 2.0",
        "let value = min(1, 2.0)",
        "let value = sqrt(4)",
        "let value = abs(false)",
        "let value = int(true)",
        "let value = f32(\"42\")",
        "let value = is_nan(1)",
        "let value = float(Point { x: 3.5 })",
        "if 0.5 {}",
        "for i in 0..3.5 {}",
        "assert 1.0f32",
        "print(random(2.5))",
    ] {
        let program = format!("struct Point {{ x: float }} fn main() {{ {bad} }}");
        let error = scythe::analyze(&program).unwrap_err();
        assert_eq!(error.code, "E0401", "{bad}: {error:?}");
        assert!(error.edit.is_none());
    }
    let error =
        scythe::analyze("struct Point { x: float } fn main() { let Point = 1 }").unwrap_err();
    assert_eq!(error.code, "E0301");
    let fixture = Fixture::new("fn main() { let t: f32 = 1.0 }");
    let out = fixture.cli("check", &["--json"]);
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["expected"], "f32");
    assert_eq!(diagnostic["actual"], "float");
    assert!(diagnostic["help"].as_str().unwrap().contains("0.5f32"));
}

#[test]
fn cache_and_reaper_respect_float_dependencies() {
    let src = r#"
        struct Ball { y: f64 }
        fn above(ball: Ball) -> bool { return abs(ball.y) >= 0.25 }
        test "boundary" {assert above(Ball { y: -0.25 })}
        test "sqrt" {assert f32(sqrt(9.0)) == 3f32}
    "#;
    let f = Fixture::new(src);
    let test = || serde_json::from_str::<Value>(&success(f.cli("test", &["--json"]))).unwrap();
    assert_eq!(test()["executed"], 2);
    assert_eq!(test()["cached"], 2);
    let row: Value = serde_json::from_str(&success(f.cli("inspect", &["Ball", "--json"]))).unwrap();
    assert_eq!(row["fields"][0]["type"], "float");
    fs::write(&f.file, src.replace(">=", "=>")).unwrap();
    let result: Value =
        serde_json::from_str(&success(f.cli("repair", &["--apply", "--json"]))).unwrap();
    assert_eq!(result["verification"]["executed"], 2);
    assert_eq!(result["verification"]["cached"], 0);
    assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    fs::write(&f.file, src.replace(">= 0.25", ">= 0.5")).unwrap();
    let result = f.cli("test", &["--json"]);
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["failed"], 1);
    assert_eq!(report["cached"], 1);
    assert_eq!(report["tests"][0]["name"], "boundary");
}

#[test]
fn a_float_input_cannot_become_a_cached_pass() {
    // The call is syntactically reachable but dynamically skipped, so no input
    // is required. A change to the condition could make it observable.
    let f = Fixture::new(
        r#"
        fn read() -> float {return read_float()}
        test "effect" {assert true || read() == 3.0}
        test "pure" {assert is_finite(max(float(3), f64(4.0f32)))}
    "#,
    );
    success(f.cli("test", &[]));
    let report: Value = serde_json::from_str(&success(f.cli("test", &["--json"]))).unwrap();
    assert_eq!(report["executed"], 1);
    assert_eq!(report["tests"][0]["cached"], false);
    assert_eq!(report["tests"][1]["cached"], true);
}

#[test]
fn both_widths_preserve_their_rounded_values_across_io() {
    let program = "fn main() {
        for i in 0..read_int() {
            let x = read_float()
            print(x)
            print(f32(x))
        }
    }";
    let f = Fixture::new(program);
    let mut values = vec![
        0.0,
        -0.0,
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        f64::MAX,
        f64::from(f32::from_bits(1)),
        f64::from(f32::MAX),
        -1.125,
        0.1,
    ];
    let mut seed = 2027u64;
    for _ in 0..80 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let x = f64::from_bits(seed);
        if x.is_finite() {
            values.push(x)
        }
    }
    let mut input = format!("{}\n", values.len());
    for value in &values {
        input.push_str(&format!("{value:e}\n"));
    }
    for flags in [&[][..], &["--release"][..]] {
        let out = success(f.with_input("run", flags, &input));
        let mut lines = out.lines();
        for &value in &values {
            let wide: f64 = lines.next().unwrap().parse().unwrap();
            let narrow: f32 = lines.next().unwrap().parse().unwrap();
            assert_eq!(wide.to_bits(), value.to_bits());
            assert_eq!(narrow.to_bits(), (value as f32).to_bits());
        }
        assert!(lines.next().is_none());
    }
}

#[test]
fn decimal_rounding_is_the_same_in_either_profile() {
    let f = Fixture::new(
        "fn main(){
        print(0.1 + 0.2)
        print(0.1f32 + 0.2f32)
        print(-0.0)
        print(1.0 / 0.0)
        print(-1.0 / 0.0)
        print(0.0 / 0.0)
    }",
    );
    for flags in [&[][..], &["--release"][..]] {
        let out = success(f.cli("run", flags));
        let mut lines = out.lines();
        assert_eq!(
            lines.next().unwrap().parse::<f64>().unwrap().to_bits(),
            (0.1_f64 + 0.2).to_bits()
        );
        assert_eq!(
            lines.next().unwrap().parse::<f32>().unwrap().to_bits(),
            (0.1_f32 + 0.2).to_bits()
        );
        assert_eq!(lines.collect::<Vec<_>>(), ["-0", "inf", "-inf", "nan"]);
    }
}
