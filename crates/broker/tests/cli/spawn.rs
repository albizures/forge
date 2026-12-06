//! Starting an Agent with its Instructions.
use crate::support::{FakeHerdr, Shell, World};
use serde_json::{Value, json};

fn environment(herdr: &FakeHerdr) -> Value {
    herdr.params("tab.create").pop().unwrap()["env"].clone()
}

#[test]
fn a_child_reads_its_instructions_and_replies() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let arguments = [
        "spawn", "claude", "--name", "fixer", "--", "--model", "haiku",
    ];
    let spawned = planner.run_input(&arguments, "Fix it.\n").ok();
    let work = world.work();
    assert_eq!(
        spawned,
        format!(
            "started fixer (claude, account ~/.claude) in {work}, tab w1:t7, pane w1:p7\n\
             its Session was seen; that is no proof that it read its Instructions.\n\
             Instructions are c1.1 (Request)\n\
             next: forge-broker wait c1.1 --timeout 12h (run in the background)\n",
        )
    );
    assert_eq!(
        herdr.params("tab.create"),
        [json!({
            "workspace_id": "w1", "cwd": work, "label": "fixer", "focus": false,
            "env": {"FORGE_BROKER_DIR": world.daemon_directory()}
        })]
    );
    let session = herdr.chosen_session();
    assert_eq!(
        herdr.params("agent.start"),
        [json!({
            "name": format!("broker-{}", &session[..8]), "kind": "claude", "pane_id": "w1:p7",
            "timeout_ms": 30000,
            "args": ["--model", "haiku", "--session-id", session, "--name", "fixer",
                "You are the broker Agent fixer, spawned by planner. Run: forge-broker guide. Then run: \
                 forge-broker read c1, and do what it says. If the broker refuses either command, stop \
                 and say so here; do not register."]
        })]
    );
    let child = world.child(&herdr);
    let read = child.run(&["read", "c1"]).ok();
    assert!(
        read.starts_with("--- c1.1  Request from planner  "),
        "{read}"
    );
    assert!(read.contains("\n  Fix it.\n"), "{read}");
    child.run_input(&["reply", "c1.1"], "Fixed.").ok();
    let waited = planner.run(&["wait", "c1.1"]).ok();
    assert!(
        waited.starts_with("reply: c1.2 from fixer answers c1.1 (ok)"),
        "{waited}"
    );
}

#[test]
fn a_pi_child_in_an_account_of_its_own() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let account = world.root().join("account");
    std::fs::create_dir(&account).unwrap();
    let planner = world
        .parent("planner")
        // Neither is of Pi.
        .env("CLAUDE_CONFIG_DIR", "/elsewhere")
        .env("CLAUDE_CODE_SESSION_ID", "session-of-planner");
    let spawned = planner
        .run_input(
            &[
                "spawn",
                "pi",
                "--no-reply",
                "--config-dir",
                account.to_str().unwrap(),
                "--",
                "--thinking",
                "off",
                "-a",
            ],
            "Look around.",
        )
        .ok();
    let name = spawned.split_whitespace().nth(1).unwrap();
    assert!(name.starts_with("pi-"), "{spawned}");
    assert!(
        spawned.starts_with(&format!("started {name} (pi, account ~/account) in ")),
        "{spawned}"
    );
    // Nothing to wait for.
    assert!(spawned.ends_with("\nInstructions are c1.1\n"), "{spawned}");
    assert_eq!(
        environment(&herdr),
        json!({"PI_CODING_AGENT_DIR": account, "FORGE_BROKER_DIR": world.daemon_directory()})
    );
    let started = herdr.params("agent.start").pop().unwrap();
    assert_eq!(started["kind"], "pi");
    let arguments: Vec<&str> = started["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument.as_str().unwrap())
        .collect();
    assert_eq!(arguments[..4], ["--thinking", "off", "-a", "--session-id"]);
    assert_eq!(arguments[5..7], ["--name", name]);
    let child = world
        .pi(&herdr.chosen_session())
        .in_herdr(&world.herdr_socket());
    let read = child.run(&["read", "c1"]).ok();
    assert!(
        read.starts_with("--- c1.1  Message from planner  "),
        "{read}"
    );
    assert!(read.contains("\n  Look around.\n"), "{read}");
    child.run_input(&["reply", "c1.1"], "No.").failed(1);
}

#[test]
fn the_tab_gets_the_callers_account_and_nothing_else() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    // It reaches the daemon in the default directory, with no Forge variable set.
    let default = world.root().join(".local/share");
    std::fs::create_dir_all(&default).unwrap();
    std::os::unix::fs::symlink(world.daemon_directory(), default.join("forge-broker")).unwrap();
    let planner = world
        .parent("planner")
        .without_env("FORGE_BROKER_DIR")
        .env("CLAUDE_CONFIG_DIR", world.root())
        .env("PI_CODING_AGENT_DIR", "/elsewhere")
        .env("ANTHROPIC_API_KEY", "key")
        .env("BROKER_SOCKET", world.socket())
        .env("FORGE_BROKER_LOG", "debug");
    let spawned = planner.run_input(&["spawn", "claude"], "Look.").ok();
    assert!(
        spawned.contains(&format!("(claude, account {})", "~/")),
        "{spawned}"
    );
    assert_eq!(
        environment(&herdr),
        json!({"CLAUDE_CONFIG_DIR": world.root()})
    );
    // Without it, the tab gets nothing.
    let plain = planner.without_env("CLAUDE_CONFIG_DIR");
    plain.run_input(&["spawn", "claude"], "Look.").ok();
    assert_eq!(environment(&herdr), json!({}));
    // An empty broker directory is the default one for the Child as well, so it stays empty.
    let empty = plain.env("FORGE_BROKER_DIR", "");
    empty.run_input(&["spawn", "claude"], "Look.").ok();
    assert_eq!(environment(&herdr), json!({"FORGE_BROKER_DIR": ""}));
}

#[test]
fn the_flags_choose_another_herdr_workspace_and_directory() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let own = world.herdr();
    let other_socket = world.root().join("other.sock");
    let other = FakeHerdr::new(&other_socket);
    other.shell(&shell);
    let directory = world.root().join("work/inner");
    std::fs::create_dir(&directory).unwrap();
    let planner = world.parent("planner");
    let before = own.requests();
    let spawned = planner
        .run_input(
            &[
                "spawn",
                "claude",
                "--cwd",
                "inner",
                "--herdr-socket",
                other_socket.to_str().unwrap(),
                "--workspace",
                "w5",
            ],
            "Look.",
        )
        .ok();
    assert!(spawned.contains("/work/inner, tab "), "{spawned}");
    let tab = other.params("tab.create").pop().unwrap();
    assert_eq!(tab["workspace_id"], "w5");
    assert_eq!(tab["cwd"], format!("{}/inner", world.work()));
    assert_eq!(own.requests(), before);
}

#[test]
fn instructions_come_from_a_file_unchanged() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    std::fs::write(world.root().join("work/todo"), "`a` $b \"c\"\n\n  d\n").unwrap();
    planner.run(&["spawn", "claude", "--file", "todo"]).ok();
    let read = world.child(&herdr).run(&["read", "c1"]).ok();
    assert!(read.contains("\n  `a` $b \"c\"\n  \n    d\n"), "{read}");
}

#[test]
fn agents_shows_where_an_agent_came_from() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let _herdr = world.herdr_with(&shell);
    let planner = world
        .parent("planner")
        .env("SECRET", "environment-value")
        .env("CLAUDE_CONFIG_DIR", world.root());
    planner
        .run_input(
            &[
                "spawn",
                "claude",
                "--name",
                "fixer",
                "--",
                "--append-system-prompt",
                "Be \"brief\".\nDo not guess.",
            ],
            "Fix it.",
        )
        .ok();
    world
        .operator()
        .run_input(
            &["spawn", "claude", "--name", "helper", "--operator"],
            "Help.",
        )
        .ok();
    let listed = world.person().run(&["agents"]).ok();
    let parent = |name: &str| {
        let row = listed.lines().find(|row| row.starts_with(name)).unwrap();
        row.split_whitespace().nth_back(1).unwrap()
    };
    assert_eq!(parent("planner"), "-", "{listed}");
    assert_eq!(parent("fixer"), "planner", "{listed}");
    assert_eq!(parent("helper"), "Operator", "{listed}");

    let shown = world.person().run(&["agents", "fixer"]).ok();
    let spawn = shown
        .split("\n\n")
        .find(|part| part.starts_with("spawned by "))
        .unwrap();
    let lines: Vec<&str> = spawn.lines().collect();
    assert!(
        lines[0].starts_with("spawned by planner (Session session-of-planner) at "),
        "{shown}"
    );
    assert!(lines[0].contains(": started at "), "{shown}");
    assert_eq!(
        lines[1..],
        [
            format!("  claude, account ~/, in {}", world.work()),
            format!(
                "  tab w1:t7, pane w1:p7 in workspace w1 of {}",
                world.herdr_socket().display()
            ),
            r#"  arguments ["--append-system-prompt","Be \"brief\".\nDo not guess."]"#.to_owned(),
            "  Instructions are c1.1".to_owned(),
        ]
    );
    assert!(shown.contains(" spawn  "), "{shown}");
    let shown = world.person().run(&["agents", "helper"]).ok();
    assert!(shown.contains("\nspawned by the Operator at "), "{shown}");
    assert!(!shown.contains("Help."), "{shown}");
    let shown = world.person().run(&["agents", "planner"]).ok();
    assert!(!shown.contains("spawned"), "{shown}");
}

#[test]
fn being_started_is_the_first_sighting() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    planner
        .run_input(&["spawn", "claude", "--name", "fixer"], "Fix it.")
        .ok();
    // Seen as it started only, so this absence is evidence.
    herdr.list([]);
    let waited = planner.run(&["inbox"]).ok();
    assert!(waited.contains("c1.1"), "{waited}");
    let (state, _) = world.state("fixer");
    assert!(
        state.starts_with("unknown, not found in herdr at "),
        "{state}"
    );
}

#[test]
fn a_session_that_was_not_chosen_is_unregistered() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    planner
        .run_input(&["spawn", "claude", "--name", "fixer"], "Fix it.")
        .ok();
    let other = world.claude("other").in_herdr(&world.herdr_socket());
    let refused = other.run(&["read", "c1"]).failed(5);
    assert!(refused.starts_with("not registered: "), "{refused}");
    // Nor is one of the other vendor with the chosen ID.
    let pi = world.pi(&herdr.chosen_session());
    let refused = pi.run(&["instructions"]).failed(5);
    assert!(refused.starts_with("not registered: "), "{refused}");
}

#[test]
fn the_tab_gets_the_callers_forge_variables_as_they_are() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    // The broker reads neither FORGE_HOME nor FORGE_PROFILE, so any value is passed on as it is.
    let planner = world
        .parent("planner")
        .env("FORGE_HOME", "relative/home")
        .env("FORGE_PROFILE", "");
    planner.run_input(&["spawn", "claude"], "Look.").ok();
    assert_eq!(
        environment(&herdr),
        json!({
            "FORGE_HOME": "relative/home",
            "FORGE_PROFILE": "",
            "FORGE_BROKER_DIR": world.daemon_directory(),
        })
    );
}

#[test]
fn a_relative_broker_directory_arrives_joined_to_the_callers_directory() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let inner = world.root().join("work/inner");
    std::fs::create_dir(&inner).unwrap();
    let planner = world
        .parent("planner")
        .env("FORGE_BROKER_DIR", "../../broker")
        .in_directory(&inner);
    let arguments = ["spawn", "claude", "--cwd", ".."];
    planner.run_input(&arguments, "Look.").ok();
    let joined = format!("{}/inner/../../broker", world.work());
    assert_eq!(environment(&herdr), json!({"FORGE_BROKER_DIR": joined}));
}
