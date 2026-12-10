//! `start` in a herdr tab, the default Terminal: the CLI opens an unfocused tab whose environment
//! holds the Agent's identity, waits for the pane's shell to be at its prompt, has herdr run
//! crew's launcher there, and waits for herdr to show an agent of the Kind in the pane.
use crate::support::{PANE, Shell, TAB, World, arg};
use forge_identity::{PublicKey, check};
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant, SystemTime},
};

/// crew's public key, as `identity key` shows it.
fn public_key(world: &World) -> PublicKey {
    let shown = world.person().run(&["identity", "key"]).ok();
    shown.lines().next().unwrap().parse().unwrap()
}

#[test]
fn a_herdr_start_runs_the_kind_in_an_unfocused_tab_holding_its_identity() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    let shown = world
        .in_herdr()
        .env("FORGE_PROFILE", "work")
        .env("CLAUDE_CONFIG_DIR", "/accounts/claude")
        // An account that does not exist has trusted nothing.
        .run(&[
            "start",
            "claude",
            "--label",
            "fixer",
            "--prompt",
            "Fix it.",
            "--skip-trust-check",
        ])
        .ok();
    assert_eq!(shown, format!("s1 started in a herdr tab, pane {PANE}\n"));

    let record = world.record("s1");
    assert_eq!(record.kind, "claude");
    assert_eq!(record.args, ["Fix it."]);
    assert_eq!(record.cwd, world.work());
    let token = &record.env["FORGE_IDENTITY"];
    let checked = check(token, &[public_key(&world)], SystemTime::now()).unwrap();
    assert_eq!(checked.start.as_deref(), Some("s1"));

    let tab = &herdr.params("tab.create")[0];
    assert_eq!(tab["workspace_id"], "w1");
    assert_eq!(tab["label"], "fixer");
    assert_eq!(tab["focus"], false);
    assert_eq!(tab["cwd"], arg(&world.work()));
    assert_eq!(
        tab["env"],
        json!({
            "FORGE_IDENTITY": token,
            "FORGE_CREW_LABEL": "fixer",
            "FORGE_CREW_START": "s1",
            "FORGE_CREW_DIR": arg(&world.daemon_directory()),
            "FORGE_PROFILE": "work",
            "CLAUDE_CONFIG_DIR": "/accounts/claude",
        })
    );

    let shown: Value = world.person().json(&["show", "fixer"]);
    let place = &shown["start"]["place"];
    assert_eq!(shown["start"]["state"], "started");
    assert_eq!(shown["start"]["terminal"], "herdr");
    assert_eq!(place["herdr_socket"], arg(&world.herdr_socket()));
    assert_eq!(place["herdr_workspace"], "w1");
    assert_eq!(place["herdr_tab"], TAB);
    assert_eq!(place["herdr_pane"], PANE);
    assert_eq!(shown["start"]["principal"], checked.principal.to_string());
}

#[test]
fn a_host_tab_gets_the_profiles_variables_but_no_other_tools() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .env("FORGE_HOME", "/forge")
        .env("FORGE_PROFILE", "work")
        .env("FORGE_RECORDS_DIR", "/records")
        .env("FORGE_BROKER_LOG", "debug")
        .run(&["start", "claude", "--label", "fixer", "--prompt", "Fix it."])
        .ok();
    let env = &herdr.params("tab.create")[0]["env"];
    let forge: Vec<&str> = env
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with("FORGE_"))
        .collect();
    assert_eq!(
        forge,
        [
            "FORGE_CREW_DIR",
            "FORGE_CREW_LABEL",
            "FORGE_CREW_START",
            "FORGE_HOME",
            "FORGE_IDENTITY",
            "FORGE_PROFILE"
        ]
    );
    assert_eq!(env["FORGE_HOME"], "/forge");
    assert_eq!(env["FORGE_CREW_DIR"], arg(&world.daemon_directory()));
}

#[test]
fn a_multi_line_prompt_and_flags_with_control_characters_reach_the_kind_intact() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    let prompt = "Review the diff.\n\nThen say:\n  'done' \"now\" $HOME `x`\n";
    let flag = "--append-system-prompt=a\tb\u{1b}[31m;\nc";
    world
        .in_herdr()
        .run_input(
            &[
                "start",
                "pi",
                "--label",
                "reviewer",
                "--prompt-file",
                "-",
                "--",
                flag,
            ],
            prompt,
        )
        .ok();
    let record = world.record("s1");
    assert_eq!(record.kind, "pi");
    assert_eq!(record.args, [flag, prompt]);

    // Typed: the launcher by its absolute path, and the launch file, which is gone.
    let typed = herdr.params("pane.send_input");
    assert_eq!(typed.len(), 1);
    let text = typed[0]["text"].as_str().unwrap();
    let launcher = world.daemon_directory().join("launchers/pi");
    let file = text
        .strip_prefix(&format!("'{}' '", arg(&launcher)))
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(file.starts_with(arg(&world.daemon_directory().join("launches/s1-"))));
    assert!(!std::path::Path::new(file).exists());
    assert_eq!(typed[0]["pane_id"], PANE);
}

#[test]
fn the_tab_environment_carries_the_token_and_nothing_typed_does() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .env("FORGE_IDENTITY", "the-callers-own-token")
        .run(&[
            "start",
            "claude",
            "--label",
            "fixer",
            "--prompt",
            "secret plan",
        ])
        .ok();
    let token = world.record("s1").env["FORGE_IDENTITY"].clone();
    assert_ne!(token, "the-callers-own-token");
    assert_eq!(
        herdr.params("tab.create")[0]["env"]["FORGE_IDENTITY"],
        token
    );
    for typed in herdr.params("pane.send_input") {
        let text = typed["text"].as_str().unwrap();
        assert!(!text.contains(&token), "{text}");
        assert!(!text.contains("secret plan"), "{text}");
    }
}

#[test]
fn the_herdr_is_chosen_before_any_start_exists() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    let start = ["start", "claude", "--label", "fixer"];

    let message = world.person().run(&start).refused(1, "refused");
    assert_eq!(
        message,
        "no herdr is known: HERDR_SOCKET_PATH is not set. Give --herdr-socket and --workspace.\n\
         hint: forge-crew start --terminal headless\n"
    );

    // A workspace of the Caller's own herdr means nothing in another.
    let other = world.work().join("other.sock");
    let message = world
        .in_herdr()
        .run(&[&start[..], &["--herdr-socket", arg(&other)]].concat())
        .refused(1, "refused");
    assert_eq!(
        message,
        "no workspace of the herdr on ~/work/other.sock is known. Give --workspace.\n"
    );
    let message = world
        .in_herdr()
        .run(
            &[
                &start[..],
                &["--herdr-socket", arg(&other), "--workspace", "w2"],
            ]
            .concat(),
        )
        .refused(6, "herdr-unavailable");
    assert!(message.starts_with("no herdr answers on "), "{message}");

    herdr.speak(23);
    let message = world.in_herdr().run(&start).refused(1, "refused");
    assert_eq!(
        message,
        "this herdr speaks protocol 23, and crew starts Agents in herdr 22 only. Everything but \
         starting in herdr still works.\nhint: forge-crew start --terminal headless\n"
    );

    assert_eq!(herdr.methods(), ["ping"]);
    assert_eq!(
        world.person().json(&["agents", "--all"]),
        json!({"agents": []})
    );
}

/// The launch files left in crew's directory.
fn launch_files(world: &World) -> usize {
    std::fs::read_dir(world.daemon_directory().join("launches"))
        .unwrap()
        .count()
}

#[test]
fn a_workspace_herdr_does_not_find_fails_and_nothing_is_typed() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    herdr.refuse("tab.create", "workspace_not_found");
    let message = world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .refused(1, "failed");
    assert_eq!(
        message,
        "s1 failed, and nothing of it runs: herdr refused to open a tab: refused \
         (\"workspace_not_found\").\nhint: forge-crew show s1\n"
    );
    assert_eq!(herdr.methods(), ["ping", "tab.create"]);
    assert_eq!(launch_files(&world), 0);
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "failed");
    assert_eq!(shown["start"]["place"]["herdr_workspace"], "w1");
}

#[test]
fn a_shell_never_at_its_prompt_fails_and_its_bare_tab_is_closed() {
    let world = World::new();
    let shell = Shell::starting();
    let herdr = world.herdr(&shell);
    let message = world
        .in_herdr()
        .run_with(quick(), &["start", "claude", "--label", "fixer"])
        .refused(1, "failed");
    assert_eq!(
        message,
        "s1 failed, and nothing of it runs: its shell never was at a prompt; its bare tab was \
         closed.\nhint: forge-crew show s1\n"
    );
    assert_eq!(herdr.params("tab.close"), [json!({"tab_id": TAB})]);
    assert!(herdr.params("pane.send_input").is_empty());
    assert_eq!(launch_files(&world), 0);
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["place"]["herdr_pane"], PANE);
}

#[test]
fn a_tab_whose_shell_runs_something_is_left_open() {
    let world = World::new();
    let shell = Shell::with_job();
    shell.set(rustix::termios::LocalModes::ICANON, true);
    let herdr = world.herdr(&shell);
    let message = world
        .in_herdr()
        .run_with(quick(), &["start", "claude", "--label", "fixer"])
        .refused(1, "failed");
    assert!(
        message.contains("its shell never was at a prompt; its tab was left open."),
        "{message}"
    );
    assert!(herdr.params("tab.close").is_empty());
}

#[test]
fn a_pane_herdr_has_lost_fails() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    herdr.refuse("pane.send_input", "pane_not_found");
    let message = world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .refused(1, "failed");
    assert!(
        message.starts_with(
            "s1 failed, and nothing of it runs: herdr refused to run its launcher: refused \
             (\"pane_not_found\");"
        ),
        "{message}"
    );
    assert_eq!(launch_files(&world), 0);
}

#[test]
fn a_lost_answer_is_uncertain() {
    // Looked at next: with no tab known, crew cannot tell; a pane that holds no agent of the
    // Kind is Ended.
    for (lost, next) in [("tab.create", "uncertain"), ("pane.send_input", "ended")] {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr(&shell);
        herdr.hang_up_on(lost);
        let message = world
            .in_herdr()
            .run(&["start", "claude", "--label", "fixer"])
            .refused(7, "uncertain");
        assert!(
            message.starts_with("s1 may be running, but crew cannot tell: herdr may have "),
            "{lost}: {message}"
        );
        let shown: Value = world.person().json(&["show", "s1"]);
        assert_eq!(shown["start"]["state"], next, "{lost}");
    }
}

#[test]
fn a_launcher_run_with_no_agent_seen_in_time_is_uncertain() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    herdr.run_nothing();
    let message = world
        .in_herdr()
        .run_with(quick(), &["start", "claude", "--label", "fixer", "--json"])
        .refused_json(7, "uncertain");
    assert_eq!(
        message,
        "s1 may be running, but crew cannot tell: herdr ran its launcher, but showed no claude \
         agent in its pane in time."
    );
    assert!(herdr.methods().contains(&"agent.list".to_owned()));
    // Looked at next, its pane still holds no agent of the Kind.
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");
    assert_eq!(shown["start"]["place"]["herdr_tab"], TAB);
}

/// Limits under which a herdr launch gives up soon.
fn quick() -> forge_crew::Limits {
    forge_crew::Limits {
        launch: std::time::Duration::from_millis(600),
        lookup: std::time::Duration::from_millis(200),
        poll: std::time::Duration::from_millis(20),
        ..forge_crew::Limits::default()
    }
}

#[test]
fn a_failure_the_cli_reports_after_the_launch_deadline_is_kept_with_its_reason() {
    let mut world = World::without_daemon();
    world.start(forge_crew::Limits {
        launch: Duration::from_millis(300),
        ..forge_crew::Limits::default()
    });
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    let release = herdr.refuse_when_released("tab.create", "workspace_not_found");
    let caller = world.in_herdr();
    let starting = thread::spawn(move || {
        caller.run(&["start", "claude", "--label", "fixer", "--prompt", "Fix it."])
    });
    // Looked at past the deadline while herdr is still opening the tab, it reads uncertain.
    let deadline = Instant::now() + Duration::from_secs(10);
    while herdr.params("tab.create").is_empty() {
        assert!(Instant::now() < deadline, "no tab.create");
        thread::sleep(Duration::from_millis(5));
    }
    loop {
        let shown: Value = world.person().json(&["show", "fixer"]);
        if shown["start"]["state"] == "uncertain" {
            break;
        }
        assert!(Instant::now() < deadline, "{shown}");
        thread::sleep(Duration::from_millis(50));
    }
    drop(release);
    let message = starting.join().unwrap().refused(1, "failed");
    assert!(message.starts_with("s1 failed"), "{message}");

    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "failed");
    let reason = shown["start"]["reason"].as_str().unwrap();
    assert!(
        reason.starts_with("herdr refused to open a tab"),
        "{reason}"
    );
}
