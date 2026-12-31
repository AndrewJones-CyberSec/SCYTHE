mod common;
use common::{success, Fixture};
use scythe::format::{format_source, same_tokens};
use serde_json::Value;
use std::{fs, process::Command};

#[test]
fn formatter_preserves_comments_strings_ranges_line_endings_and_meaning() {
    let src = "fn main( ){\r\n// { ☀ }\r\nprint( \"{} //  ß\" )// keep  this\r\nfor i in 0 ..= 1{\r\nprint(-1 - -i)\r\n}\r\n}";
    let expected = "fn main() {\r\n    // { ☀ }\r\n    print(\"{} //  ß\") // keep  this\r\n    for i in 0..=1 {\r\n        print(-1 - -i)\r\n    }\r\n}";
    let f = Fixture::new(src);
    assert_eq!(success(f.cli("fmt", &[])), expected);
    let check = f.cli("fmt", &["--check", "--json"]);
    assert_eq!(check.status.code(), Some(1));
    let j: Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(j["changed"], true);
    assert_eq!(j["written"], false);
    assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    let write = success(f.cli("fmt", &["--write", "--json"]));
    assert_eq!(
        serde_json::from_str::<Value>(&write).unwrap()["written"],
        true
    );
    assert_eq!(fs::read_to_string(&f.file).unwrap(), expected);
    success(f.cli("fmt", &["--check"]));
    assert_eq!(
        success(f.cli("run", &[])).replace("\r\n", "\n"),
        "{} //  ß\n-1\n0\n"
    );
}

#[test]
fn formatting_is_idempotent_and_retains_tokens_across_examples() {
    for dir in ["examples", "benchmarks"] {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "scy") {
                let src = fs::read_to_string(&path).unwrap();
                let text = format_source(&src).unwrap();
                assert!(same_tokens(&src, &text), "{path:?}");
                assert_eq!(format_source(&text).unwrap(), text, "{path:?}");
                scythe::analyze(&text).unwrap();
            }
        }
    }
    assert!(!same_tokens("x - 1", "x + 1"));
    assert!(!same_tokens("return\nx", "return x"));
    let src = "fn f(x:f32)->f32{return -(x+2.5e-2f32)}\n";
    assert_eq!(
        format_source(src).unwrap(),
        "fn f(x: f32) -> f32 { return -(x + 2.5e-2f32) }\n"
    );
}

#[test]
fn format_refuses_bad_syntax_invalid_flags_and_linked_files() {
    let f = Fixture::new("fn f( {");
    let out = f.cli("fmt", &["--write", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(serde_json::from_slice::<Value>(&out.stdout).unwrap()["diagnostics"].is_array());
    assert_eq!(fs::read_to_string(&f.file).unwrap(), "fn f( {");
    for (cmd, args) in [
        ("fmt", vec!["--write", "--check"]),
        ("check", vec!["--write"]),
        ("lint", vec!["--check"]),
        ("fmt", vec!["--apply"]),
    ] {
        assert_eq!(f.cli(cmd, &args).status.code(), Some(2));
    }
    fs::write(&f.file, "fn f(){}").unwrap();
    fs::hard_link(&f.file, f.dir.join("alias.scy")).unwrap();
    assert_eq!(f.cli("fmt", &["--write"]).status.code(), Some(1));
    assert_eq!(fs::read_to_string(&f.file).unwrap(), "fn f(){}");
}

#[test]
fn lint_finds_only_disconnected_helpers_including_recursive_cycles() {
    let src = "fn a(){ b() }\nfn b(){ a() }\nfn live(){}\nfn helper(){}\nfn main(){ if false {live()} }\ntest \"call\" { helper() }";
    let f = Fixture::new(src);
    let out = f.cli("lint", &["--json"]);
    assert_eq!(out.status.code(), Some(1));
    let j: Value = serde_json::from_slice(&out.stdout).unwrap();
    let warnings = j["findings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    for (i, name) in ["a", "b"].iter().enumerate() {
        let warning = &warnings[i];
        assert_eq!(warning["code"], "W0001");
        assert_eq!(warning["name"], *name);
        assert_eq!(warning["span"]["line"], i + 1);
        assert_eq!(warning["span"]["column"], 4);
    }
    assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    success(f.cli("check", &[]));
    let explanation = success(
        Command::new(env!("CARGO_BIN_EXE_scythe"))
            .args(["explain", "W0001"])
            .output()
            .unwrap(),
    );
    assert!(explanation.contains("call path"));
}

#[test]
fn tools_work_without_clang_and_format_handles_unresolved_names() {
    for (src, command) in [
        ("fn helper(){}", "lint"),
        ("fn main(){print(unknown)}", "fmt"),
        ("fn main(){print(1)}", "lint"),
    ] {
        let f = Fixture::new(src);
        let text = success(
            Command::new(env!("CARGO_BIN_EXE_scythe"))
                .env("SCYTHE_CLANG", f.dir.join("missing"))
                .arg(command)
                .arg(&f.file)
                .arg("--json")
                .output()
                .unwrap(),
        );
        let doc: Value = serde_json::from_str(&text).unwrap();
        if command == "fmt" {
            assert_eq!(doc["formatted"], "fn main() { print(unknown) }");
        } else {
            assert_eq!(doc["findings"], serde_json::json!([]));
        }
        assert_eq!(fs::read_to_string(&f.file).unwrap(), src);
    }
}
