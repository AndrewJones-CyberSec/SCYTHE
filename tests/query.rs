mod common;
use common::{success, Fixture};
use serde_json::{json, Value};

const SOURCE: &str = r#"fn reward(points: int) -> int { return max(points, 0) }
test "through game" { assert game(4) == 9 }
fn game(x: int) -> int { return reward(x) + reward(x + 1) }
fn main() { print(game(4)) }
test "雪" { assert reward(-1) == 0 }
"#;

fn report(f: &Fixture, command: &str, args: &[&str]) -> Value {
    let mut flags = args.to_vec();
    flags.push("--json");
    let output = success(f.cli(command, &flags));
    let result: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(result["ok"], true);
    assert_eq!(result["command"], command);
    assert_eq!(result["file"], json!(f.file));
    result
}

#[test]
fn map_and_inspect_are_read_only_and_preserve_source_locations() {
    let f = Fixture::new(SOURCE);
    let map = report(&f, "map", &[]);
    assert_eq!(map["functions"][1]["signature"], "fn game(x: int) -> int");
    assert_eq!(map["tests"][0]["span"]["line"], 2);
    let text = success(f.cli("map", &[]));
    assert!(text.find("through game").unwrap() < text.find("fn game").unwrap());
    let reward = report(&f, "inspect", &["reward"]);
    assert_eq!(reward["definition"], SOURCE.lines().next().unwrap());
    assert_eq!(reward["callees"], json!(["max"]));
    assert_eq!(reward["reaching_tests"], json!(["through game", "雪"]));
    assert_eq!(reward["span"], map["functions"][0]["span"]);
    assert!(success(f.cli("inspect", &["reward"])).contains("through game"));
    assert_eq!(std::fs::read_to_string(&f.file).unwrap(), SOURCE);
    assert_eq!(std::fs::read_dir(&f.dir).unwrap().count(), 1);
}

#[test]
fn direct_sites_include_nested_uses_and_dependencies_follow_calls() {
    let f = Fixture::new(SOURCE);
    let result = report(&f, "callers", &["reward"]);
    let callers = result["callers"].as_array().unwrap();
    assert_eq!(callers.len(), 2);
    assert_eq!(callers[0]["name"], "game");
    assert_eq!(callers[0]["sites"].as_array().unwrap().len(), 2);
    assert_eq!(callers[1]["kind"], "test");
    assert_eq!(callers[1]["name"], "雪");
    for caller in callers {
        for site in caller["sites"].as_array().unwrap() {
            let start = site["start"].as_u64().unwrap() as usize;
            let end = site["end"].as_u64().unwrap() as usize;
            assert_eq!(&SOURCE[start..end], "reward");
        }
    }
    assert_eq!(callers[1]["sites"][0]["column"], 19);
    let print = report(&f, "callers", &["print"]);
    assert_eq!(print["callers"][0]["name"], "main");
    let deps = report(&f, "dependencies", &["main"]);
    assert_eq!(deps["functions"], json!(["reward", "game"]));
    assert_eq!(deps["builtins"], json!(["max", "print"]));
    assert!(success(f.cli("dependencies", &["main"])).contains("max"));
}

#[test]
fn missing_symbols_arguments_and_bad_source_exit_nonzero_with_json() {
    let f = Fixture::new(SOURCE);
    for (command, args) in [
        ("inspect", vec!["missing", "--json"]),
        ("callers", vec!["--json"]),
        ("dependencies", vec!["unknown", "--json"]),
        ("map", vec!["main", "--json"]),
    ] {
        let output = f.cli(command, &args);
        assert!(!output.status.success());
        let err: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(err["ok"], false);
        assert!(err["error"].is_string());
    }
    let broken = Fixture::new("fn main() { print(no_such_name) }");
    let output = broken.cli("map", &["--json"]);
    assert!(!output.status.success());
    let diagnostic: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(diagnostic["diagnostics"][0]["category"], "name");
}
