mod common;
use common::{success, Fixture};
use std::{fs, process::Command};

#[test]
fn hello_builds_standalone_and_responds_to_changes() {
    let f = Fixture::new(include_str!("../examples/hello.scy"));
    success(f.cli("check", &[]));
    success(f.cli("build", &["-o", "hello"]));
    let binary = f.dir.join("hello");
    assert_eq!(
        success(Command::new(&binary).output().unwrap()),
        "Hello, World!\n"
    );
    fs::write(&f.file, "fn main() { print(\"Hello, Scythe!\") }").unwrap();
    assert_eq!(success(f.cli("run", &[])), "Hello, Scythe!\n");
    assert_eq!(
        success(Command::new(&binary).output().unwrap()),
        "Hello, World!\n"
    );
    fs::write(&f.file, "fn main() { print(1 + false) }").unwrap();
    let fail = f.cli("build", &["-o", "hello"]);
    assert!(!fail.status.success());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("int"));
    assert_eq!(
        success(Command::new(&binary).output().unwrap()),
        "Hello, World!\n"
    );
}
#[test]
fn changing_damage_changes_result() {
    let source = include_str!("../examples/player_health.scy");
    let f = Fixture::new(source);
    assert_eq!(success(f.cli("run", &[])), "75\n");
    fs::write(&f.file, source.replace("health, 25", "health, 40")).unwrap();
    assert_eq!(success(f.cli("run", &["--release"])), "60\n");
}
