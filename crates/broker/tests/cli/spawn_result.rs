//! What a Spawn says became of it.
use crate::support::{
    Proxy, Shell, World, body, brief, herdr::claude, post, record, refused_as_other_content, short,
};
use broker::Limits;
use std::os::unix::net::UnixListener;

#[test]
fn a_child_that_is_not_seen_is_uncertain() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.launch_nothing();
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    assert_eq!(
        planner.run_input(&spawn, "Fix it.").failed(7),
        format!(
            "uncertain: fixer (claude, account ~/.claude) in {} may be running, but its Session was not seen. \
             Its Instructions are c1.1.\n\
             next: look at pane w1:p7 of {}. broker agents fixer shows whether it was seen later.\n",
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
    herdr.launch_nothing();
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
    herdr.launch_nothing();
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
    herdr.launch_nothing();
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
    herdr.launch_nothing();
    let planner = world.parent("planner");
    let spawning = planner.start_input(&["spawn", "claude", "--name", "fixer"], "Fix it.");
    herdr.until_asked("agent.start");
    let child = world.child(&herdr);
    child.run(&["read", "c1"]).ok();
    let spawned = spawning.end().ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
}

#[test]
fn a_retry_finds_the_first_attempt_and_launches_nothing() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let socket = world.root().join("proxy.sock");
    let proxy = Proxy::start(&socket, &world.socket(), 1);
    let spawned = planner
        .env("BROKER_SOCKET", &socket)
        .run_input(&["spawn", "claude", "--name", "fixer"], "Fix it.")
        .ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
    assert_eq!(proxy.requests(), 2);
    let started = ["tab.create", "agent.start"].map(|method| herdr.params(method).len());
    assert_eq!(started, [1, 1]);
}

#[test]
fn a_spawn_whose_answer_is_lost_is_unknown_and_says_how_to_check() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let _herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let socket = world.root().join("proxy.sock");
    let _proxy = Proxy::start(&socket, &world.socket(), usize::MAX);
    let spawn = ["spawn", "claude", "--name", "fixer"];
    let build = broker::Build::current();
    let unknown = planner
        .env("BROKER_SOCKET", &socket)
        .run_build_input(short(), build, &spawn, "Fix it.")
        .failed(7);
    assert_eq!(
        unknown,
        "unknown: the answer to this spawn was lost; it may have been done.\n\
         next: broker agents fixer; it shows this Spawn if there was one. Do this before spawning again.\n"
    );
    let shown = world.person().run(&["agents", "fixer"]).ok();
    assert!(shown.contains("\nspawned by planner "), "{shown}");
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
    herdr.launch_nothing();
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
        let socket = world.root().join("recorder.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let spawning = planner.env("BROKER_SOCKET", &socket).start_input(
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
        // Of one that failed, nothing is kept that says what it was for.
        let removed = [
            ("Fix it.", "Break!!"),
            ("haiku", "other"),
            ("/.claude\"", "/.clawed\""),
            ("\"replace\":false", "\"replace\": true"),
        ];
        let removed = if fails { &removed[..0] } else { &removed[..] };
        if !fails {
            // With a header that fits.
            let header = |text: &str| format!("content-length: {}", body(text).len());
            let changed = request.replace("\"reply\":true", "\"reply\":false");
            let changed = changed.replace(&header(&request), &header(&changed));
            let refused = post(&world.socket(), &changed);
            assert!(refused.contains("other content"), "{refused}");
        }
        for (from, to) in kept.iter().chain(removed) {
            refused_as_other_content(&world, &request, from, to);
        }
        let asked = ["tab.create", "agent.start"].map(|method| herdr.params(method).len());
        assert_eq!(asked, [1, 1]);
    }
}
