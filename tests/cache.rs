mod common;
use common::{success, Fixture};
use serde_json::Value;
use std::{fs, process::Command};

const EXAMPLE: &str = r#"
fn inc(n:int) -> int { return n + 1 }
fn outer(n:int) -> int { return inc(n) }
fn echo(n:int) { print(n) }
fn unused() -> int { return 99 }
test "depends" { assert outer(4) == 5 }
test "separate" { assert 2 + 2 == 4 }
test "prints" { echo(7) }
test "random" { assert random(1) == 0 }
"#;

fn run(f: &Fixture, opts: &[&str], status: i32) -> Value {
    let mut args = opts.to_vec();
    args.push("--json");
    let r = f.cli("test", &args);
    assert_eq!(r.status.code(), Some(status), "{r:?}");
    serde_json::from_slice(&r.stdout).unwrap()
}

#[test]
fn edits_and_clean_builds_agree() {
    let f = Fixture::new(EXAMPLE);
    let first = run(&f, &[], 0);
    assert_eq!(first["executed"], 4);
    let warm = run(&f, &[], 0);
    assert_eq!(warm["cached"], 2);
    assert_eq!(warm["executed"], 2);
    assert_eq!(warm["tests"][2]["stdout"], "7\n");
    assert_eq!(warm["tests"][3]["cached"], false);
    fs::write(
        &f.file,
        format!("// comment\n{}", EXAMPLE.replace("return 99", "return 100")),
    )
    .unwrap();
    assert_eq!(run(&f, &[], 0)["cached"], 2);
    // A changed grandchild invalidates the first test. The checker still
    // visits unused parts of the file. No failing verdict may be reused.
    fs::write(&f.file, EXAMPLE.replace("n + 1", "n + 2")).unwrap();
    for _ in 0..2 {
        let changed = run(&f, &[], 1);
        assert_eq!(changed["cached"], 1);
        assert_eq!(changed["tests"][0]["ok"], false);
        assert_eq!(changed["tests"][1]["cached"], true);
        let clean = run(&f, &["--clean"], 1);
        assert_eq!(clean["executed"], 4);
        assert_eq!(changed["failed"], clean["failed"]);
        for i in 0..4 {
            for field in ["name", "ok", "status", "stdout", "stderr"] {
                assert_eq!(changed["tests"][i][field], clean["tests"][i][field]);
            }
        }
    }
    fs::write(&f.file, EXAMPLE.replace("return 99", "return false")).unwrap();
    assert_eq!(run(&f, &[], 1)["diagnostics"][0]["code"], "E0401");
}

#[test]
fn settings_corruption_and_unavailable_cache_fall_back_to_execution() {
    let f = Fixture::new("test \"fast\" { assert 7 > 2 }");
    assert_eq!(run(&f, &[], 0)["executed"], 1);
    assert_eq!(run(&f, &[], 0)["cached"], 1);
    assert_eq!(run(&f, &["--release"], 0)["cached"], 0);
    assert_eq!(run(&f, &["--release"], 0)["cached"], 1);
    let folder = f.cache.path().join("scythe/tests-v1");
    for entry in fs::read_dir(folder).unwrap() {
        fs::write(entry.unwrap().path(), [0; 64]).unwrap();
    }
    assert_eq!(run(&f, &[], 0)["executed"], 1);
    assert_eq!(run(&f, &[], 0)["cached"], 1);
    assert_eq!(run(&f, &["--clean"], 0)["cached"], 0);
    // Point the cache at an ordinary file instead of a directory.
    let output = Command::new(env!("CARGO_BIN_EXE_scythe"))
        .env("XDG_CACHE_HOME", &f.file)
        .args(["test", "--json"])
        .arg(&f.file)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["executed"],
        1
    );
}

#[test]
fn cached_tests_cannot_authorize_repair() {
    let good = "fn enough(x:int)->bool { return x >= 5 } test \"boundary\" {assert enough(5)}";
    let f = Fixture::new(good);
    assert_eq!(run(&f, &[], 0)["executed"], 1);
    assert_eq!(run(&f, &[], 0)["cached"], 1);
    fs::write(&f.file, good.replace(">=", "=>")).unwrap();
    let result: Value =
        serde_json::from_str(&success(f.cli("repair", &["--apply", "--json"]))).unwrap();
    assert_eq!(result["verification"]["executed"], 1);
    assert_eq!(result["verification"]["cached"], 0);
    assert_eq!(result["edits"][0]["exercised_by"][0], "boundary");
    assert_eq!(fs::read_to_string(&f.file).unwrap(), good);
}

#[test]
fn body_importing_effects_stops_reusing_test() {
    let pure = "fn coin() -> int { return 0 } test \"sample\" { assert coin() == 0 }";
    let f = Fixture::new(pure);
    assert_eq!(run(&f, &[], 0)["executed"], 1);
    assert_eq!(run(&f, &[], 0)["cached"], 1);
    fs::write(&f.file, pure.replace("return 0", "return random(1)")).unwrap();
    for _ in 0..2 {
        assert_eq!(run(&f, &[], 0)["executed"], 1);
    }
}
