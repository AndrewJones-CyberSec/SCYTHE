mod common;
use common::{success, Fixture};
use serde_json::Value;
use std::{fs, process::Command};

#[test]
fn test_command_distinguishes_empty_failed_and_passing_cases() {
    let f = Fixture::new("fn main() {}");
    let empty = f.cli("test", &["--json"]);
    assert_eq!(empty.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&empty.stdout).unwrap();
    assert_eq!(v["passed"], 0);
    assert_eq!(v["ok"], false);
    fs::write(
        &f.file,
        r#"
        test "first" { assert true }
        test "failure" { assert false }
        test "after failure" { print("still running") }
    "#,
    )
    .unwrap();
    let failing = f.cli("test", &["--json"]);
    assert_eq!(failing.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&failing.stdout).unwrap();
    assert_eq!(v["passed"], 2);
    assert_eq!(v["failed"], 1);
    assert_eq!(v["tests"][2]["stdout"], "still running\n");
    assert!(v["tests"][1]["stderr"].as_str().unwrap().contains("line 3"));
    assert_eq!(fs::read_dir(&f.dir).unwrap().count(), 1);
}

#[test]
fn structured_diagnostics_and_link_free_checks() {
    let cli = env!("CARGO_BIN_EXE_scythe");
    let f = Fixture::new("fn pass(x: bool) -> bool { return x }");
    let result = Command::new(cli)
        .arg("check")
        .arg(&f.file)
        .env("SCYTHE_CLANG", f.dir.join("not-present"))
        .output()
        .unwrap();
    success(result);
    let r = f.cli("build", &["--json"]);
    assert_eq!(r.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["diagnostics"][0]["code"], "E0601");
    fs::write(&f.file, "fn main() {\n    let hero: int = false\n}").unwrap();
    let r = f.cli("check", &["--json"]);
    assert!(!r.status.success());
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    let d = &v["diagnostics"][0];
    assert_eq!(d["code"], "E0401");
    assert_eq!(d["expected"], "int");
    assert_eq!(d["actual"], "bool");
    assert_eq!(d["line"], 2);
    assert_eq!(d["column"], 21);
    assert_eq!(d["span"]["end_column"], 26);
}

#[test]
fn malformed_options_and_io_failures_do_not_overwrite_files() {
    let f = Fixture::new("fn main() { print(5) }");
    for (verb, flags) in [
        ("check", vec!["--release"]),
        ("check", vec!["--apply"]),
        ("build", vec!["-o"]),
        ("repair", vec!["--apply", "--dry-run"]),
        ("typo", vec![]),
        ("test", vec!["--bad-option"]),
    ] {
        let out = f.cli(verb, &flags);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
    }
    for output in ["demo.scy", "other.txt"] {
        let path = f.dir.join(output);
        if !path.exists() {
            fs::write(&path, "valuable").unwrap();
        }
        let before = fs::read(&path).unwrap();
        assert!(!f.cli("build", &["-o", output]).status.success());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn interactive_input_bounds_and_random() {
    let f = Fixture::new("fn main() { print(read_int()); print(read_int()) }");
    assert_eq!(
        success(f.with_input("run", &[], "  +21   -9223372036854775808\n")),
        "21\n-9223372036854775808\n"
    );
    for input in [
        "9223372036854775808",
        "-9223372036854775809",
        "-",
        "1.23",
        "",
    ] {
        let out = f.with_input("run", &["--json"], input);
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["status"], 1);
        assert!(v["stderr"].as_str().unwrap().contains("runtime error"));
    }
    fs::write(&f.file,"fn main() { for i in 0..10000 { let n = random(7); assert n >= 0 && n < 7 } print(random(1)) }").unwrap();
    assert_eq!(success(f.cli("run", &["--release"])), "0\n");
    fs::write(&f.file, "fn main() { print(random(0)) }").unwrap();
    let err = f.cli("run", &[]);
    assert!(!err.status.success());
    assert!(String::from_utf8_lossy(&err.stderr).contains("positive"));
}
