//! What a Spawn says became of it.
use crate::support::{
    Caller, Proxy, Ran, Shell, World, body, brief, herdr::claude, post, record,
    refused_as_other_content, short,
};
use forge_broker::Limits;
use std::{
    os::unix::net::UnixListener,
    path::Path,
    time::{Duration, Instant},
};

#[test]
fn a_child_that_is_not_seen_is_uncertain() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.start_nothing();
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    assert_eq!(
        planner.run_input(&spawn, "Fix it.").failed(7),
        format!(
            "uncertain: fixer (claude, account ~/.claude) in {} may be running, but its Session was not seen. \
             Its Instructions are c1.1.\n\
             next: look at pane w1:p7 of {}. forge-broker agents fixer shows whether it was seen later.\n",
            world.work(),
            world.herdr_socket().display()
        )
    );
    // Everything is kept, and nothing done twice.
    let shown = world.person().run(&["agents", "fixer"]).ok();
    assert!(shown.contains(": uncertain at "), "{shown}");
    planner.send("fixer", "Are you there?");
    planner.run_input(&spawn, "Fix it.").failed(1);
    let started = ["tab.create", "agent.start"].map(|method| herdr.params(method).len());
    assert_eq!(started, [1, 1]);
    assert!(!herdr.methods().contains(&"tab.close".to_owned()));
}

#[test]
fn another_session_in_the_pane_is_not_the_child() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.start_nothing();
    herdr.list([claude("another", "w1:p7", "idle")]);
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    planner.run_input(&spawn, "Fix it.").failed(7);
}

#[test]
fn a_later_sighting_starts_it() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.start_nothing();
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    planner.run_input(&spawn, "Fix it.").failed(7);
    herdr.list([claude(&herdr.chosen_session(), "w1:p7", "working")]);
    world.person().run(&["agents"]).ok();
    let shown = world.person().run(&["agents", "fixer"]).ok();
    assert!(shown.contains(": started at "), "{shown}");
}

#[test]
fn a_later_command_of_its_session_starts_it() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.start_nothing();
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    planner.run_input(&spawn, "Fix it.").failed(7);
    // Even one that is refused.
    world.child(&herdr).run(&["read", "c9"]).failed(1);
    let shown = world.person().run(&["agents", "fixer"]).ok();
    assert!(shown.contains(": started at "), "{shown}");
}

#[test]
fn a_command_of_the_chosen_session_is_enough() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.start_nothing();
    let planner = world.parent("planner");
    let spawning = planner.start_input(&["spawn", "claude", "--name", "fixer"], "Fix it.");
    herdr.until_asked("agent.start");
    let child = world.child(&herdr);
    child.run(&["read", "c1"]).ok();
    let spawned = spawning.end().ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
}

#[test]
fn a_retry_finds_the_first_attempt_and_starts_nothing() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let socket = world.side_socket("proxy");
    let proxy = Proxy::start(&socket, &world.socket(), 1);
    let spawned = planner
        .through(&socket)
        .run_input(&["spawn", "claude", "--name", "fixer"], "Fix it.")
        .ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
    assert_eq!(proxy.requests(), 2);
    let started = ["tab.create", "agent.start"].map(|method| herdr.params(method).len());
    assert_eq!(started, [1, 1]);
}

#[test]
fn a_repeated_spawn_with_the_name_that_was_made_up_is_another() {
    for fails in [false, true] {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        if fails {
            herdr.refuse("agent.start", "agent_name_taken");
        }
        let planner = world.parent("planner");
        let socket = world.side_socket("recorder");
        let listener = UnixListener::bind(&socket).unwrap();
        let spawning = planner
            .through(&socket)
            .start_input(&["spawn", "claude"], "Fix it.");
        let (request, _) = record(&listener, &world.socket());
        spawning.end();
        let label = herdr.params("tab.create")[0]["label"].clone();
        let changed = request.replace("\"name\":null", &format!("\"name\":{label}"));
        assert_ne!(changed, request);
        let header = |text: &str| format!("content-length: {}", body(text).len());
        let changed = changed.replace(&header(&request), &header(&changed));
        let refused = post(&world.socket(), &changed);
        assert!(refused.contains("other content"), "{refused}");
    }
}

/// Spawns `fixer` with every answer lost, long before the daemon gives up. Returns the check that
/// it prints, as arguments.
fn lost(world: &World, planner: &Caller, daemon: &Path, limits: Limits) -> Vec<String> {
    let socket = world.side_socket("proxy");
    let _proxy = Proxy::start(&socket, daemon, usize::MAX);
    let spawn = ["spawn", "claude", "--name", "fixer"];
    let unknown = planner
        .clone()
        .through(&socket)
        .run_build_input(limits, forge_broker::Build::current(), &spawn, "Fix it.")
        .failed(7);
    let check = unknown
        .strip_prefix(
            "unknown: the answer to this spawn was lost; it may have been done.\nnext: forge-broker ",
        )
        .and_then(|check| {
            check.strip_suffix(
                "; it says what became of this Spawn, if there was one. Do this before spawning again.\n",
            )
        })
        .unwrap_or_else(|| panic!("{unknown}"));
    check.split(' ').map(str::to_owned).collect()
}

fn run(caller: &Caller, args: &[String]) -> Ran {
    caller.run(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Limits with which the CLI does not wait for a Spawn.
fn impatient() -> Limits {
    Limits {
        spawn: Duration::ZERO,
        ..short()
    }
}

#[test]
fn the_check_of_a_lost_answer_finds_a_hidden_child_and_what_becomes_of_it() {
    let world = World::new();
    let shell = Shell::starting();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let check = lost(&world, &planner, &world.socket(), impatient());
    let shown = run(&planner, &check).ok();
    assert!(
        shown.contains(": not known yet, as it is still being spawned\n"),
        "{shown}"
    );
    assert!(shown.contains("\nspawned by planner "), "{shown}");
    assert!(herdr.params("agent.start").is_empty());
    shell.show_prompt();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !run(&planner, &check).ok().contains(": started at ") {
        assert!(Instant::now() < deadline);
    }
}

#[test]
fn the_check_of_a_lost_answer_finds_a_failed_spawn_and_its_tab() {
    let mut world = World::new();
    let shell = Shell::with_job();
    let herdr = world.herdr_with(&shell);
    herdr.refuse("agent.start", "agent_name_taken");
    let planner = world.parent("planner");
    let check = lost(&world, &planner, &world.socket(), short());
    let failed = format!(
        "failed: fixer was not started: herdr refused to start it (agent_name_taken). \
         Nothing of it is kept, and its Name is free. Tab w1:t7 was not closed.\n\
         next: look at pane w1:p7 of {} before spawning again.\n",
        world.herdr_socket().display()
    );
    assert_eq!(run(&planner, &check).failed(1), failed);
    world.stop();
    world.start(Limits::default());
    assert_eq!(run(&world.person(), &check).failed(1), failed);
}

#[test]
fn the_check_of_a_lost_answer_tells_that_there_was_no_spawn() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    let nobody = world.root().join("nobody.sock");
    let check = lost(&world, &planner, &nobody, impatient());
    assert_eq!(
        run(&planner, &check).failed(1),
        format!("refused: no Spawn {} was stored.\n", check[1])
    );
    assert!(herdr.params("tab.create").is_empty());
}

#[test]
fn a_spawn_whose_answer_is_lost_is_unknown_and_says_how_to_check() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let _herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let check = lost(&world, &planner, &world.socket(), short());
    let shown = run(&world.person(), &check).ok();
    assert!(shown.contains("\nspawned by planner "), "{shown}");
    assert_eq!(shown, world.person().run(&["agents", "fixer"]).ok());
}

#[test]
fn one_that_a_stopped_daemon_left_behind_is_uncertain() {
    let mut world = World::new();
    let shell = Shell::starting();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let spawning = planner.start_input(&["spawn", "claude", "--name", "fixer"], "Fix it.");
    herdr.until_asked("pane.process_info");
    world.stop();
    let before = herdr.requests();
    world.start(Limits::default());
    let uncertain = spawning.end().failed(7);
    assert!(uncertain.starts_with("uncertain: fixer "), "{uncertain}");
    assert_eq!(herdr.requests(), before);
    let shown = world.person().run(&["agents", "fixer"]).ok();
    assert!(shown.contains(": uncertain at "), "{shown}");
}

#[test]
fn one_whose_daemon_stopped_after_the_start_is_uncertain_and_not_resumed() {
    let mut world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.start_nothing();
    let planner = world.parent("planner");
    let spawning = planner.start_input(&["spawn", "claude", "--name", "fixer"], "Fix it.");
    herdr.until_asked("agent.get");
    world.stop();
    let before = herdr.requests();
    world.start(Limits::default());
    let uncertain = spawning.end().failed(7);
    assert!(
        uncertain.contains(" may be running, but the daemon stopped midway. "),
        "{uncertain}"
    );
    assert_eq!(herdr.requests(), before);
}

#[test]
fn it_goes_on_if_its_caller_goes() {
    let world = World::new();
    let shell = Shell::starting();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let spawning = planner.start_input(&["spawn", "claude", "--name", "fixer"], "Fix it.");
    herdr.until_asked("pane.process_info");
    spawning.kill();
    shell.show_prompt();
    herdr.until_asked("agent.start");
    world.child(&herdr).run(&["read", "c1"]).ok();
}

#[test]
fn a_repeated_spawn_must_be_the_same() {
    for fails in [false, true] {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        if fails {
            herdr.refuse("agent.start", "agent_name_taken");
        }
        let planner = world.parent("planner");
        world.parent("another");
        let socket = world.side_socket("recorder");
        let listener = UnixListener::bind(&socket).unwrap();
        let planner = planner.through(&socket);
        let spawning = planner.start_input(
            &[
                "spawn", "claude", "--name", "fixer", "--", "--model", "haiku",
            ],
            "Fix it.",
        );
        let (request, answer) = record(&listener, &world.socket());
        spawning.end();
        assert_eq!(body(&post(&world.socket(), &request)), body(&answer));
        let kept = [
            ("session-of-planner", "session-of-another"),
            ("\"name\":\"fixer\"", "\"name\":\"fixes\""),
            (
                "\"vendor\":\"claude\",\"name\"",
                "\"vendor\":\"pi\",    \"name\"",
            ),
            ("/work\"", "/wurk\""),
            ("\"workspace\":\"w1\"", "\"workspace\":\"w2\""),
            ("/herdr.sock", "/hurdr.sock"),
        ];
        let compared = [
            ("Fix it.", "Break!!"),
            ("haiku", "other"),
            ("/.claude\"", "/.clawed\""),
            ("\"said\":false", "\"said\": true"),
            ("\"replace\":false", "\"replace\": true"),
            ("\"name\":\"fixer\"", "\"name\":null   "),
            ("/recorder\"", "/recordes\""),
        ];
        // With a header that fits.
        let header = |text: &str| format!("content-length: {}", body(text).len());
        for (from, to) in [
            ("\"reply\":true", "\"reply\":false"),
            ("\"arguments\":[\"--model\",\"haiku\"]", "\"arguments\":[]"),
        ] {
            let changed = request.replace(from, to);
            assert_ne!(changed, request);
            let changed = changed.replace(&header(&request), &header(&changed));
            let refused = post(&world.socket(), &changed);
            assert!(refused.contains("other content"), "{refused}");
        }
        for (from, to) in kept.iter().chain(&compared) {
            refused_as_other_content(&world, &request, from, to);
        }
        // Nothing but the Forge variables is forwarded.
        let foreign = request.replace("\"FORGE_BROKER_DIR\":", "\"LD_LIBRARY_PATH\" :");
        assert_ne!(foreign, request);
        let refused = post(&world.socket(), &foreign);
        assert!(refused.starts_with("HTTP/1.1 4"), "{refused}");
        assert!(refused.contains("LD_LIBRARY_PATH"), "{refused}");
        let asked = ["tab.create", "agent.start"].map(|method| herdr.params(method).len());
        assert_eq!(asked, [1, 1]);
    }
}
