mod common;
use common::{success, Fixture};
use serde_json::Value;
use std::{fs, process::Command};

#[test]
fn corrections_preview_apply_and_repeat() {
    for (src, before, after, output) in [
        (
            include_str!("../examples/broken/variable.scy"),
            "damgae",
            "damage",
            "75\n",
        ),
        (
            include_str!("../examples/broken/typo.scy"),
            "pritn",
            "print",
            "75\n",
        ),
        (
            include_str!("../examples/broken/parenthesis.scy"),
            "double(21 ",
            "double(21) ",
            "42\n",
        ),
        (
            include_str!("../examples/broken/comparison.scy"),
            "=>",
            ">=",
            "true\n",
        ),
    ] {
        let f = Fixture::new(src);
        let check = f.cli("check", &["--json"]);
        assert_eq!(check.status.code(), Some(1));
        let diagnostic: Value = serde_json::from_slice(&check.stdout).unwrap();
        let proposed = &diagnostic["diagnostics"][0]["edits"][0];
        let preview: Value = serde_json::from_str(&success(f.cli("repair", &["--json"]))).unwrap();
        assert_eq!(preview["edits"][0]["span"], proposed["span"]);
        assert_eq!(preview["verified"], true);
        assert_eq!(preview["verification"]["passed"], 1);
        assert_eq!(preview["applied"], false);
        assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
        let apply = success(f.cli("repair", &["--apply"]));
        assert!(apply.contains("Applied 1 verified"), "{apply}");
        let expected = src.replacen(before, after, 1);
        assert_eq!(fs::read_to_string(&f.file).unwrap(), expected);
        assert_eq!(success(f.cli("run", &[])), output);
        assert!(success(f.cli("repair", &["--apply"])).contains("No compiler errors"));
        assert_eq!(fs::read_to_string(&f.file).unwrap(), expected);
    }
}

#[test]
fn corrects_multiple_errors_in_original_coordinates() {
    let src="fn main() {\r\n    prnt(\"♥ => pritn\"  // prnt stays\r\n}\r\nfn ok(n: int) -> bool { return n => 1 }\r\ntest \"checks\" { main(); assert ok(1) }\r\n";
    let f = Fixture::new(src);
    let result: Value =
        serde_json::from_str(&success(f.cli("repair", &["--apply", "--json"]))).unwrap();
    assert_eq!(result["applied"], true);
    let edits = result["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 3);
    for edit in edits {
        let start = edit["span"]["start"].as_u64().unwrap() as usize;
        let end = edit["span"]["end"].as_u64().unwrap() as usize;
        assert_eq!(edit["before"], &src[start..end]);
    }
    let expected = src
        .replace("prnt(\"♥ => pritn\"", "print(\"♥ => pritn\")")
        .replace("n =>", "n >=");
    assert_eq!(fs::read_to_string(&f.file).unwrap(), expected);
}

#[test]
fn failure_or_ambiguity_preserves_source() {
    for (src, reason) in [
        (
            "fn main() { pritn(1) } test \"no\" { assert false }",
            "failed verification",
        ),
        ("fn main() { pritn(1) }", "No tests"),
        (
            "fn main() { prnt(1) } fn punt(n:int){} test \"ok\" { main() }",
            "No unique",
        ),
        (
            "fn main() { pritn(1); let bad = true + 1 } test \"ok\" { main() }",
            "No unique",
        ),
        (
            "test \"no rewriting tests\" { assert 3 => 1 }",
            "cannot change a test",
        ),
        ("test \"typo\" { pritn(3) }", "cannot change a test"),
        ("test \"missing\" { print(3 }", "cannot change a test"),
    ] {
        let f = Fixture::new(src);
        let result = f.cli("repair", &["--apply", "--json"]);
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        let failure: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(failure["applied"], false);
        assert_eq!(failure["verified"], false);
        assert!(
            failure["reason"].as_str().unwrap().contains(reason),
            "{failure}"
        );
        assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    }
}
#[test]
fn no_tests_is_preview_only() {
    let f = Fixture::new("fn main() { pritn(\"hello\") }");
    let result: Value =
        serde_json::from_str(&success(f.cli("repair", &["--dry-run", "--json"]))).unwrap();
    assert_eq!(result["verified"], false);
    assert_eq!(result["built"], true);
    assert_eq!(result["applied"], false);
}

#[test]
fn failed_link_does_not_replace_source() {
    let src = include_str!("../examples/broken/typo.scy");
    let f = Fixture::new(src);
    let result = Command::new(env!("CARGO_BIN_EXE_scythe"))
        .args(["repair", "--apply"])
        .arg(&f.file)
        .env("SCYTHE_CLANG", f.dir.join("does-not-exist"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("SCYTHE_CLANG"));
    assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
}

#[cfg(unix)]
#[test]
fn apply_does_not_follow_links() {
    let src = include_str!("../examples/broken/typo.scy");
    let f = Fixture::new(src);
    let real = f.dir.join("real.scy");
    fs::rename(&f.file, &real).unwrap();
    std::os::unix::fs::symlink(&real, &f.file).unwrap();
    assert!(!f.cli("repair", &["--apply"]).status.success());
    assert_eq!(fs::read_to_string(&real).unwrap(), src);
    assert!(f.file.is_symlink());
}

#[test]
fn passing_but_unrelated_or_skipped_tests_cannot_authorize_a_write() {
    for src in [
        "fn main() { pritn(1) } test \"unrelated\" { assert true }",
        "fn show(n: int) { if n == 0 { pritn(n) } } test \"missed branch\" { show(1) }",
        "fn condition(n: int) -> bool { return n == 0 || n => 1 } test \"short circuit\" { assert condition(0) }",
        "fn demo() { pritn(1); if false { pritn(2) } } test \"partial\" { demo() }",
    ]{
        let f=Fixture::new(src);
        let preview:Value=serde_json::from_str(&success(f.cli("repair",&["--json"]))).unwrap();
        assert_eq!(preview["verification"]["passed"],1);
        assert_eq!(preview["verified"],false,"{src}");
        let apply=f.cli("repair",&["--apply"]);
        assert!(!apply.status.success(),"{src}");
        assert!(String::from_utf8_lossy(&apply.stdout).contains("not exercised"));
        assert_eq!(fs::read_to_string(&f.file).unwrap(),src);
    }
}

#[test]
fn different_tests_can_exercise_different_edits() {
    let src="fn f(n: int) { if n > 0 { prnt(n) } else { pritn(0) } } test \"positive\" { f(1) } test \"other\" { f(0) }";
    let f = Fixture::new(src);
    let apply: Value =
        serde_json::from_str(&success(f.cli("repair", &["--apply", "--json"]))).unwrap();
    assert_eq!(apply["verified"], true);
    assert_eq!(apply["edits"][0]["exercised_by"][0], "positive");
    assert_eq!(apply["edits"][1]["exercised_by"][0], "other");
    assert!(apply["verification"]["tests"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["stderr"] == ""));
}

#[cfg(any(windows, unix))]
#[test]
fn apply_leaves_hard_linked_sources_intact() {
    let src = include_str!("../examples/broken/field.scy");
    let f = Fixture::new(src);
    let other = f.dir.join("linked.scy");
    fs::hard_link(&f.file, &other).unwrap();
    let out = f.cli("repair", &["--apply"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("multiple hard links"));
    assert_eq!(fs::read_to_string(other).unwrap(), src);
    assert_eq!(fs::read_to_string(f.file).unwrap(), src);
}

#[test]
fn variable_typo_fixes_only_a_unique_in_scope_read() {
    let src = r#"fn f(health:int)->int {
    // healht is misspelled
    let label = "healht"
    if health > 0 { return healht }
    return 0
}
test "positive" { assert f(5) == 5 }
test "skipped" { assert f(0) == 0 }
"#;
    let f = Fixture::new(src);
    let edit: Value =
        serde_json::from_str(&success(f.cli("repair", &["--apply", "--json"]))).unwrap();
    assert_eq!(edit["edits"][0]["code"], "E0302");
    assert_eq!(
        edit["edits"][0]["exercised_by"],
        serde_json::json!(["positive"])
    );
    assert_eq!(
        fs::read_to_string(&f.file).unwrap(),
        src.replace("return healht", "return health")
    );
}

#[test]
fn variable_rule_refuses_ambiguity_writes_and_invisible_names() {
    for src in [
        "fn f(score:int, shore:int) { print(store) }",
        "fn f(score:int) { if true { let score=2; print(socre) } }",
        "fn f() { if true { let score=2 }; print(socre) }",
        "fn f() { print(socre); let score=2 }",
        "fn f(score:int) { socre = 5 }",
        "fn f(score:int) { socre += 5 }",
        "struct P{x:int} fn f(player:P) { palyer.x = 5 }",
        "fn f(mut score:int) { f(mut socre) }",
        "fn f(x:int) { print(y) }",
        "fn f(prnit:int) { print(print) }",
    ] {
        let f = Fixture::new(src);
        let result = f.cli("repair", &["--apply", "--json"]);
        assert_eq!(result.status.code(), Some(1), "{src}");
        let j: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(j["edits"], serde_json::json!([]), "{src}: {j}");
        assert!(
            j["reason"].as_str().unwrap().contains("E0302"),
            "{src}: {j}"
        );
        assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    }
}

#[test]
fn variable_rule_requires_tests_to_reach_the_read_and_pass() {
    for src in [
        r#"fn f(score:int)->bool {return score == 0 || socre > 2}
           test "only skips" {assert f(0)}"#,
        r#"fn f(score:int)->int {return socre}
           test "fails" {assert f(3) == 4}"#,
        r#"test "no edits here" { let score = 4; assert socre == 4 }"#,
    ] {
        let f = Fixture::new(src);
        let result = f.cli("repair", &["--apply", "--json"]);
        assert_eq!(result.status.code(), Some(1), "{src}");
        assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    }
}
