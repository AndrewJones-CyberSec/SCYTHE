mod common;
use common::{success, Fixture};
use std::io::Write;
use std::process::{Command, Stdio};

fn play(f: &Fixture, input: &str) -> String {
    let mut app = Command::new(f.dir.join("play"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    app.stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    success(app.wait_with_output().unwrap())
}

fn build(source: &str) -> Fixture {
    let f = Fixture::new(source);
    success(f.cli("build", &["--release", "-o", "play"]));
    success(f.cli("test", &["--release", "--clean"]));
    f
}

#[test]
fn sequences_match_known_values() {
    let f = build(include_str!("../examples/fibonacci.scy"));
    assert_eq!(play(&f, ""), "0\n1\n1\n2\n3\n5\n8\n13\n21\n34\n55\n89\n");
    let f = build(include_str!("../examples/primes.scy"));
    let list: Vec<i32> = play(&f, "").lines().map(|n| n.parse().unwrap()).collect();
    assert_eq!(
        list,
        [
            2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83,
            89, 97
        ]
    );
}

#[test]
fn calculator_handles_invalid_choices_and_zero() {
    let f = build(include_str!("../examples/calculator.scy"));
    for (input, expected) in [
        ("40 1 2", "42"),
        ("40 2 2", "38"),
        ("40 3 2", "80"),
        ("41 4 2", "20"),
        ("12 4 0", "You cannot divide by zero."),
        ("12 7", "Please choose an operation from 1 to 4."),
    ] {
        assert_eq!(play(&f, input).lines().last(), Some(expected));
    }
}

#[test]
fn guessing_game_can_be_won_and_quit() {
    let f = build(include_str!("../examples/guessing_game.scy"));
    let output = play(&f, "23 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20");
    assert!(output.contains("Try a number"));
    assert!(output.contains("You found it!"));
    assert!(!output.contains("Lower!"));
    let attempts = output.lines().last().unwrap().parse::<usize>().unwrap();
    assert!((1..=20).contains(&attempts));
    assert_eq!(output.matches("Higher!").count() + 1, attempts);
    let quit = play(&f, "0");
    assert!(quit.contains("The number was"));
    assert!((1..=20).contains(&quit.lines().last().unwrap().parse::<i32>().unwrap()));
}

#[test]
fn all_adventure_routes_have_an_ending() {
    let f = build(include_str!("../examples/rpg.scy"));
    for (route, ending) in [
        ("1 1 1", "KEEPER OF THE TIDE"),
        ("1 1 2", "KEEPER OF THE TIDE"),
        ("1 2 1", "SAFE HARBOUR"),
        ("1 2 2", "FOGBOUND"),
        ("2 1 1", "FOGBOUND"),
        ("2 1 2", "SAFE HARBOUR"),
        ("2 2 1", "FOGBOUND"),
        ("2 2 2", "SAFE HARBOUR"),
    ] {
        let out = play(&f, &format!("0 {route}"));
        assert!(out.contains("Enter 1 or 2."));
        assert_eq!(out.lines().last(), Some(ending), "{route}");
    }
}

#[test]
fn game_motion_and_learning_run_with_native_floats() {
    let f = build(include_str!("../examples/jump.scy"));
    assert_eq!(
        play(&f, ""),
        "Height every quarter second\n1.75\n3\n3.75\n4\n3.75\n3\n1.75\n0\nDistance travelled\n6\n"
    );
    let f = build(include_str!("../examples/learn.scy"));
    let prediction: f32 = play(&f, "").lines().last().unwrap().parse().unwrap();
    assert!((prediction - 7.0).abs() < 1e-5);
}

#[test]
fn interactive_distance_handles_extremes() {
    let f = build(include_str!("../examples/distance.scy"));
    for (input, answer) in [
        ("1.5 2", "2.5"),
        ("-3e0 4.0", "5"),
        ("0.0 0", "0"),
        (
            "1.7e308 1.7e308",
            "This distance is too large to represent.",
        ),
    ] {
        assert_eq!(play(&f, input).lines().last(), Some(answer));
    }
}
