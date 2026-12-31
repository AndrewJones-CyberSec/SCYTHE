//! The error reference is an index into live diagnostics. Keep the list in
//! sync with production sites and make each documented case reproducible.
mod common;
use common::Fixture;
use std::{collections::BTreeSet, fs};

fn codes_in_compiler() -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    for entry in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let contents = fs::read_to_string(path).unwrap();
            // The test module at the end may use synthetic IDs in renderer tests.
            let implementation = contents.split("#[cfg(test)]").next().unwrap();
            for word in implementation.split('"') {
                if word.len() == 5
                    && word.starts_with('E')
                    && word[1..].bytes().all(|b| b.is_ascii_digit())
                {
                    codes.insert(word.to_owned());
                }
            }
        }
    }
    codes
}

#[test]
fn error_reference_lists_each_compiler_diagnostic_once() {
    let mut listed = BTreeSet::new();
    for line in include_str!("../docs/errors.md").lines() {
        if let Some(code) = line.strip_prefix("| E").and_then(|s| s.split(" |").next()) {
            if code.len() == 4 && code.bytes().all(|b| b.is_ascii_digit()) {
                assert!(
                    listed.insert(format!("E{code}")),
                    "duplicate row for E{code}"
                );
            }
        }
    }
    assert_eq!(listed, codes_in_compiler());
}

#[test]
fn error_reference_examples_report_the_documented_code() {
    let mut seen = BTreeSet::new();
    let nested = format!("fn f() {{let n={}0{} }}", "(".repeat(65), ")".repeat(65));
    for (expected, text) in [
        ("E0101", "@"),
        ("E0102", "fn f(){print(\"a\0b\")}"),
        ("E0103", r#"fn f(){print("\z")}"#),
        ("E0104", "fn f(){print(\"open"),
        ("E0201", "fn if() {}"),
        ("E0202", "fn f(x:unknown){}"),
        ("E0203", "fn f(){print(9223372036854775808)}"),
        ("E0204", "fn f(){let n=2 print(n)}"),
        ("E0205", "fn f(){get()=0}"),
        ("E0206", nested.as_str()),
        ("E0207", "fn f(){print(1}"),
        ("E0208", "fn f(){assert 5 => 4}"),
        ("E0209", r#"test " " {}"#),
        ("E0210", "fn f(){"),
        ("E0211", "struct _A { x:int }"),
        ("E0212", "struct A {x:A}"),
        ("E0213", "fn f(){g(mut a.x)}"),
        ("E0105", "fn f(){print(.5)}"),
        ("E0106", "fn f(){print(4e-)}"),
        ("E0107", "fn f(){print(1f16)}"),
        ("E0215", "fn f(){print(1e500)}"),
        ("E0216", "fn f(){print(1e-500)}"),
        ("E0301", "fn f(){} fn f(){}"),
        ("E0302", "fn f(){print(a)}"),
        ("E0303", "fn f(){pritn(5)}"),
        ("E0304", "fn f(){for i in 0..1 {i=1}}"),
        ("E0305", "struct P{health:int} fn f(p:P){print(p.healht)}"),
        ("E0401", "fn f(){let a:int=false}"),
        ("E0402", "fn f(){let a=print(5)}"),
        ("E0403", "fn f(){print()}"),
        ("E0404", "struct A{}"),
        ("E0405", "fn f(x:int){print(x.y)}"),
        ("E0406", "struct P{x:int} fn f(p:P){assert p==p}"),
        ("E0407", "struct P{x:int} fn f(){let p=P{}}"),
        ("E0408", "struct P{x:int} fn f(p:P){print(p)}"),
        ("E0501", "fn f()->int{}"),
        ("E0502", "fn f(){return; print(2)}"),
        ("E0503", "fn f(){1 + 2}"),
        ("E0504", "fn f(){break}"),
        ("E0601", "fn helper(){}"),
        ("E0602", "fn main(a:int){}"),
        ("E0701", "struct P{x:int} fn f(p:P){p.x=1}"),
        ("E0702", "fn f(a:int){print(mut a)}"),
        ("E0703", "fn f(mut a:int){ f(a) }"),
        ("E0704", "fn f(mut a:int,b:int){f(mut a,a)}"),
    ] {
        let f = Fixture::new(text);
        let out = f.cli(
            if expected == "E0601" {
                "build"
            } else {
                "check"
            },
            &["--json"],
        );
        assert_eq!(out.status.code(), Some(1), "{text}: {out:?}");
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let d = &j["diagnostics"][0];
        assert_eq!(d["code"], expected, "{text}: {j}");
        assert_eq!(
            d["edits"].as_array().unwrap().len(),
            usize::from(matches!(expected, "E0207" | "E0208" | "E0303" | "E0305")),
            "{text}"
        );
        seen.insert(expected.to_string());
    }
    // The parser only builds constructors for declared types. Exercise the
    // checker's defensive case by invalidating the declaration after parsing.
    let mut tree = scythe::parser::parse("struct P{x:int} fn f(){let p=P{x:1}}").unwrap();
    tree.structs[0].name.text = "Other".into();
    assert_eq!(scythe::check::check(&mut tree).unwrap_err().code, "E0306");
    seen.insert("E0306".to_owned());
    // Invalid float tokens are normally rejected by the lexer. See
    // parser::tests::invalid_float_token_is_diagnosed for this guard.
    seen.insert("E0214".to_owned());
    assert_eq!(seen, codes_in_compiler());
}

#[test]
fn execution_and_repair_statuses_have_separate_json_fields() {
    let f = Fixture::new("fn main()->int{return 2}");
    let out = f.cli("run", &["--json"]);
    assert_eq!(out.status.code(), Some(2));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["status"], 2);
    let empty = f.cli("test", &["--json"]);
    assert_eq!(empty.status.code(), Some(2));
    let report: serde_json::Value = serde_json::from_slice(&empty.stdout).unwrap();
    assert_eq!(report["executed"], 0);
    assert!(report.get("status").is_none());
    fs::write(&f.file, "fn main(){pritn(1)}").unwrap();
    let preview: serde_json::Value =
        serde_json::from_str(&common::success(f.cli("repair", &["--json"]))).unwrap();
    assert_eq!(preview["verified"], false);
    assert_eq!(preview["applied"], false);
    assert_eq!(f.cli("repair", &["--apply"]).status.code(), Some(1));
}

#[test]
fn documented_integer_traps_have_lines_but_input_failures_do_not() {
    let f = Fixture::new(
        r#"fn main(){
        let n=read_int()
        if n==0 { assert false }
        if n==1 { print(9223372036854775807 + 1) }
        if n==2 { print(1 / 0) }
        if n==3 { print(1 % 0) }
        if n==4 { print(-9223372036854775808 / -1) }
        if n==5 { print(-9223372036854775808 % -1) }
        print(random(0))
    }"#,
    );
    for flags in [&[][..], &["--release"][..]] {
        let name = format!("traps{}", std::env::consts::EXE_SUFFIX);
        let mut args = flags.to_vec();
        args.extend(["-o", &name]);
        common::success(f.cli("build", &args));
        for (input, reason) in [
            ("0", " on line 3: assertion failed"),
            ("1", " on line 4: integer overflow"),
            ("2", " on line 5: division by zero"),
            ("3", " on line 6: remainder by zero"),
            ("4", " on line 7: integer overflow"),
            ("5", " on line 8: integer overflow"),
            ("6", ": random requires a positive upper bound"),
            ("", ": expected an integer but input ended"),
            ("bad", ": expected a decimal integer"),
            ("12abc", ": unexpected character after integer"),
            ("9223372036854775808", ": integer input is out of range"),
        ] {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let mut child = Command::new(f.dir.join(&name))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            let result = child.wait_with_output().unwrap();
            assert_eq!(result.status.code(), Some(1));
            assert!(result.stdout.is_empty());
            assert_eq!(
                String::from_utf8(result.stderr).unwrap().trim_end(),
                format!("runtime error{reason}")
            );
        }
    }
}

#[test]
fn explain_matches_every_diagnostic_without_a_source_file_or_clang() {
    let dir = tempfile::tempdir().unwrap();
    let explain = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_scythe"))
            .current_dir(dir.path())
            .env("SCYTHE_CLANG", dir.path().join("absent"))
            .arg("explain")
            .args(args)
            .output()
            .unwrap()
    };
    for code in codes_in_compiler() {
        let output = common::success(explain(&[&code, "--json"]));
        let result: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(result["code"], code);
        assert_eq!(result["command"], "explain");
        assert_eq!(result["ok"], true);
        for key in ["meaning", "advice"] {
            assert!(!result[key].as_str().unwrap().is_empty());
        }
    }
    let human = common::success(explain(&["e0302"]));
    assert!(human.contains("E0302") && human.contains("damage") && human.contains("Reaper"));
    for args in [
        vec![],
        vec!["E0000"],
        vec!["E030"],
        vec!["Code"],
        vec!["E0302", "extra"],
        vec!["E0302", "--apply"],
    ] {
        let result = explain(&[args.as_slice(), &["--json"]].concat());
        assert_eq!(result.status.code(), Some(2));
        let error: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(error["ok"], false);
        assert!(error["error"].is_string());
    }
}
