mod common;
use common::{success, Fixture};
use serde_json::Value;
use std::fs;

#[test]
fn player_demo_and_queries_show_source_types() {
    let f = Fixture::new(include_str!("../examples/player.scy"));
    assert_eq!(success(f.cli("run", &[])), "75\n");
    let map = success(f.cli("map", &[]));
    assert!(map.contains("struct Player"));
    assert!(map.contains("fn damage(mut player: Player, amount: int)"));
    let row: Value =
        serde_json::from_str(&success(f.cli("inspect", &["Player", "--json"]))).unwrap();
    assert_eq!(row["fields"][1]["name"], "name");
    assert_eq!(row["fields"][0]["type"], "int");
    let row: Value =
        serde_json::from_str(&success(f.cli("inspect", &["damage", "--json"]))).unwrap();
    assert_eq!(
        row["signature"],
        "fn damage(mut player: Player, amount: int)"
    );
    assert_eq!(row["reaching_tests"].as_array().unwrap().len(), 2);
}

#[test]
fn nominal_types_and_borrow_diagnostics() {
    let defs = "struct Player { health:int }
        struct Rival { health:int }
        fn damage(mut p:Player, amount:int) { p.health -= amount }
        fn alive(p:Player) -> bool {return p.health > 0}
        fn read(p:Player) -> int {return p.health}
        fn touch(mut p:Player) -> int {p.health = 0; return 0}";
    for (statement, code) in [
        ("let r: Rival = hero", "E0401"),
        ("let r = Player { health: true }", "E0401"),
        ("let r = Player { health: 1, health: 2 }", "E0301"),
        ("let r = Player {}", "E0407"),
        ("let r = Player { size: 1 }", "E0305"),
        ("print(hero)", "E0408"),
        ("assert hero == hero", "E0406"),
        ("damage(hero, 1)", "E0703"),
        ("damage(mut hero, hero.health)", "E0704"),
        ("damage(mut hero, read(hero))", "E0704"),
        ("damage(mut hero, touch(mut hero))", "E0704"),
        ("print(alive(mut hero))", "E0702"),
        ("let x=3; print(x.health)", "E0405"),
        ("let x=3; damage(mut x,1)", "E0401"),
    ] {
        let src = format!("{defs}\nfn main() {{let hero = Player {{health: 100}}; {statement} }}");
        let err = scythe::analyze(&src).unwrap_err();
        assert_eq!(err.code, code, "{statement}: {err:?}");
        if statement.contains("Rival") {
            assert!(err.message.contains("Rival") && err.message.contains("Player"));
        }
    }
    for (source, code) in [
        ("struct P {}", "E0404"),
        ("struct P {x:int} struct P {y:int}", "E0301"),
        ("struct P {x:int,x:str}", "E0301"),
        ("struct P {x:int} fn P() {}", "E0301"),
        ("struct P {x:int} fn f(p:P) {p.x = 3}", "E0701"),
        (
            "struct P {x:int} fn f(p:P) {g(mut p)} fn g(mut p:P) {}",
            "E0701",
        ),
    ] {
        assert_eq!(scythe::analyze(source).unwrap_err().code, code, "{source}");
    }
}

#[test]
fn editing_a_layout_invalidates_a_previous_test() {
    let initial =
        "struct Point {x:int,y:int} test \"fields\" { let p=Point{x:2,y:4}; assert p.y==4 }";
    let f = Fixture::new(initial);
    success(f.cli("test", &[]));
    assert!(success(f.cli("test", &[])).contains("(cached)"));
    fs::write(&f.file, initial.replace("x:int,y:int", "y:int,x:int")).unwrap();
    assert!(!success(f.cli("test", &[])).contains("(cached)"));
    success(f.cli("test", &["--clean"]));
}

#[test]
fn repairs_a_unique_field_read_but_never_redirects_a_write() {
    let src = include_str!("../examples/broken/field.scy");
    let f = Fixture::new(src);
    let result: Value =
        serde_json::from_str(&success(f.cli("repair", &["--apply", "--json"]))).unwrap();
    assert_eq!(result["edits"][0]["replacement"], "health");
    assert_eq!(
        fs::read_to_string(&f.file).unwrap(),
        src.replace("healht", "health")
    );
    assert_eq!(success(f.cli("run", &[])), "true\n");
    for source in [
        "struct P{health:int} fn f(mut p:P){p.healht=0}",
        "struct P{heat:int,heal:int} fn f(p:P)->int{return p.heap}",
    ] {
        assert!(scythe::analyze(source).unwrap_err().edit.is_none());
    }
}
