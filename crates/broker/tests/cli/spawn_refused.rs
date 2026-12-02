//! What keeps a Spawn from being made at all.
use crate::support::{Caller, FakeHerdr, Shell, World};

/// Asserts that a Spawn is refused, storing nothing and asking herdr for nothing but its protocol.
#[track_caller]
fn refused(
    world: &World,
    herdr: &FakeHerdr,
    caller: &Caller,
    arguments: &[&str],
    instructions: &str,
) -> String {
    let before = names(world);
    let spawn = [&["spawn"], arguments].concat();
    let refused = caller.run_input(&spawn, instructions).failed(1);
    assert!(refused.starts_with("refused: "), "{refused}");
    assert_eq!(names(world), before);
    assert_nothing_done(world, herdr);
    refused
}

fn names(world: &World) -> Vec<String> {
    let listed = world.person().run(&["agents", "--retired"]).ok();
    let mut names: Vec<String> = listed
        .lines()
        .map(|line| line.split_whitespace().next().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

#[track_caller]
fn assert_nothing_done(world: &World, herdr: &FakeHerdr) {
    let read = world.person().run(&["read", "c1", "--operator"]).failed(1);
    assert_eq!(read, "refused: no Conversation c1.\n");
    let started = ["tab.create", "agent.start"].map(|method| herdr.params(method).len());
    assert_eq!(started, [0, 0]);
}

#[test]
fn native_arguments_that_make_it_another_session_or_no_interactive_one() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    let claude = [
        "--session-id=x",
        "--session-id x",
        "-r",
        "--resume x",
        "--resume=x",
        "-c",
        "--continue",
        "--fork-session",
        "--from-pr 3",
        "--teleport",
        "-p",
        "--print",
        "--bg",
        "--background",
        "--cloud",
        "--environment e",
        "--desktop",
        "--tmux",
        "--tmux=classic",
        "--output-format json",
        "--input-format=text",
        "--help",
        "-h",
        "--version",
        "-v",
        // Short flags that hide others.
        "-dp",
        "-pc",
        "-rx",
        // Prompts, and subcommands.
        "Do it",
        "mcp list",
        "--",
        "-- prompt",
        "--model haiku prompt",
        "--verbose prompt",
        "--model=haiku prompt",
        "--add-dir=a b",
        "-",
        "--unfamiliar x",
        "--debug a b",
        // These would take the session ID for their value.
        "--model",
        "--add-dir",
        "--model haiku --settings",
        // After a flag with a value that looks like one.
        "--model --model -p",
        "--add-dir a b -p",
        "--worktree -p",
    ];
    for arguments in claude {
        check(&planner, "claude", arguments);
    }
    let pi = [
        "--session-id x",
        "--session x",
        "--session=x",
        "--no-session",
        "--fork x",
        "-r",
        "--resume",
        "-c",
        "--continue",
        "-p",
        "--print",
        "--mode json",
        "--mode rpc",
        "--export a",
        "--list-models",
        "--help",
        "-h",
        "--version",
        "-v",
        "--api-key k",
        "--api-key=k",
        "Do it",
        "install x",
        "@file",
        "--",
        "-- prompt",
        "--model m prompt",
        "--approve prompt",
        "--unfamiliar x prompt",
        "--unfamiliar @file",
        "--model",
        "-na -p",
        "--unfamiliar -p",
    ];
    for arguments in pi {
        check(&planner, "pi", arguments);
    }
    assert_eq!(names(&world).len(), 2);
    assert_nothing_done(&world, &herdr);
}

#[track_caller]
fn check(caller: &Caller, vendor: &str, arguments: &str) {
    let arguments: Vec<&str> = arguments.split(' ').collect();
    let first = ["spawn", vendor, "--skip-trust-check", "--"];
    let spawn = [&first, arguments.as_slice()].concat();
    let refused = caller.run_input(&spawn, "Fix it.").failed(1);
    assert!(refused.starts_with("refused: "), "{refused}");
    assert!(
        refused.contains(" after --"),
        "{vendor} {arguments:?}: {refused}"
    );
}

#[test]
fn a_refusal_shows_no_native_value() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    for arguments in [
        ["--api-key", "secret"],
        ["--api-key=secret", "x"],
        ["secret", "x"],
    ] {
        let spawn = [&["pi", "--"], arguments.as_slice()].concat();
        let refused = refused(&world, &herdr, &planner, &spawn, "Fix it.");
        assert!(!refused.contains("secret"), "{refused}");
    }
}

#[test]
fn other_native_arguments_are_passed_on_as_they_are() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let spawns: [(&str, &[&str]); 8] = [
        ("claude", &["--model", "haiku", "--permission-mode", "auto"]),
        (
            "claude",
            &[
                "--add-dir",
                "a",
                "b",
                "--allowed-tools",
                "Bash(git *)",
                "Edit",
            ],
        ),
        (
            "claude",
            &[
                "--append-system-prompt",
                "-p is not for you",
                "--model=opus",
            ],
        ),
        (
            "claude",
            &[
                "--debug",
                "--worktree",
                "side",
                "--unfamiliar=x",
                "--unfamiliar",
            ],
        ),
        ("claude", &["--model", "-p"]),
        ("pi", &["--thinking", "off", "-ne", "-e", "/x.ts", "-a"]),
        (
            "pi",
            &[
                "-na",
                "--system-prompt",
                "--api-key",
                "--extension-flag",
                "value",
            ],
        ),
        ("pi", &["--approve", "--extension-flag=value", "--other"]),
    ];
    for (vendor, arguments) in spawns {
        let spawn = [&["spawn", vendor, "--skip-trust-check", "--"], arguments].concat();
        planner.run_input(&spawn, "Look.").ok();
        let started = herdr.params("agent.start").pop().unwrap();
        let passed = started["args"].as_array().unwrap();
        assert_eq!(passed[..arguments.len()], *arguments, "{vendor}");
        assert_eq!(passed[arguments.len()], "--session-id");
        assert_eq!(passed.len(), arguments.len() + 5);
    }
}

#[test]
fn no_known_herdr() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    let outside = planner.clone().without_env("HERDR_SOCKET_PATH");
    refused(&world, &herdr, &outside, &["claude"], "Fix it.");
    let relative = planner.clone().env("HERDR_SOCKET_PATH", "herdr.sock");
    refused(&world, &herdr, &relative, &["claude"], "Fix it.");
    let no_workspace = planner.clone().without_env("HERDR_WORKSPACE_ID");
    refused(&world, &herdr, &no_workspace, &["claude"], "Fix it.");
    // A workspace says nothing of another herdr.
    let other = ["claude", "--herdr-socket", "/no/herdr.sock"];
    let said = refused(&world, &herdr, &planner, &other, "Fix it.");
    assert!(said.contains("--workspace"), "{said}");
    let other = [
        "claude",
        "--herdr-socket",
        "/no/herdr.sock",
        "--workspace",
        "w1",
    ];
    let said = refused(&world, &herdr, &planner, &other, "Fix it.");
    assert_eq!(said, "refused: no herdr answers on the socket given.\n");
}

#[test]
fn a_herdr_of_another_protocol_or_none_that_is_known() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    for protocol in [21, 23] {
        herdr.speak(protocol);
        let said = refused(&world, &herdr, &planner, &["claude"], "Fix it.");
        assert_eq!(
            said,
            format!(
                "refused: this herdr speaks protocol {protocol}, and spawning was tried with 22 only.\n\
                 next: tell your user. Everything but spawning works.\n"
            )
        );
    }
    herdr.answer(|_| Some(r#"{"id":"broker","result":{"type":"pong"}}"#.to_owned()));
    refused(&world, &herdr, &planner, &["claude"], "Fix it.");
    herdr.answer(|_| Some(r#"{"id":"broker","error":{"code":"no","message":"no"}}"#.to_owned()));
    refused(&world, &herdr, &planner, &["claude"], "Fix it.");
}

#[test]
fn empty_or_over_long_instructions() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    for empty in ["", " \n"] {
        let said = refused(&world, &herdr, &planner, &["claude"], empty);
        assert!(said.contains("the Instructions are empty."), "{said}");
    }
    let long = "x".repeat(16 * 1024 + 1);
    let said = refused(&world, &herdr, &planner, &["claude"], &long);
    assert!(
        said.contains("the Instructions are over the limit of 16384 bytes."),
        "{said}"
    );
    let operator = world.operator();
    refused(&world, &herdr, &operator, &["claude", "--operator"], "");
    refused(&world, &herdr, &operator, &["claude", "--operator"], &long);
}

#[test]
fn the_longest_instructions_are_accepted() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let _herdr = world.herdr_with(&shell);
    let longest = "x".repeat(16 * 1024);
    let planner = world.parent("planner");
    planner.run_input(&["spawn", "claude"], &longest).ok();
    let operator = world.operator();
    operator
        .run_input(&["spawn", "claude", "--operator"], &longest)
        .ok();
}

#[test]
fn a_name_that_is_taken_or_is_none() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    world.agent("fixer");
    let said = refused(
        &world,
        &herdr,
        &planner,
        &["claude", "--name", "fixer"],
        "Fix it.",
    );
    assert!(
        said.starts_with("refused: fixer is taken, last seen "),
        "{said}"
    );
    for name in ["c4", "Fixer", "a_b", ""] {
        let name = format!("--name={name}");
        refused(&world, &herdr, &planner, &["claude", &name], "Fix it.");
    }
}

#[test]
fn a_directory_that_is_none() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    std::fs::write(world.root().join("work/file"), "").unwrap();
    for directory in ["nowhere", "file"] {
        refused(
            &world,
            &herdr,
            &planner,
            &["claude", "--cwd", directory],
            "Fix it.",
        );
    }
}
