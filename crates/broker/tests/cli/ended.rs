//! The evidence that a Session stopped, and what withdraws it.
use crate::support::{
    Caller, FakeHerdr, World, hasty,
    herdr::{claude, unidentified},
};
use forge_broker::Limits;
use std::time::Duration;

const SESSION: &str = "session-of-reviewer";

/// An Agent whose Session herdr shows at first, and then no more.
fn gone(world: &World) -> (FakeHerdr, Caller) {
    let herdr = world.herdr();
    herdr.list([claude(SESSION, "w1:p1", "working")]);
    let reviewer = world.agent_in_herdr("reviewer");
    herdr.list([]);
    (herdr, reviewer)
}

/// The same, observed to have Ended.
fn ended(world: &World) -> (FakeHerdr, Caller) {
    let (herdr, reviewer) = gone(world);
    world.assert_state("reviewer", "unknown, not found in herdr");
    world.assert_state("reviewer", "Ended");
    (herdr, reviewer)
}

#[test]
fn a_session_seen_before_and_absent_twice_has_ended() {
    let world = World::with_limits(hasty());
    let (herdr, _) = ended(&world);
    // That it stopped is known, whatever becomes of its herdr.
    drop(herdr);
    world.assert_state("reviewer", "Ended");
}

#[test]
fn without_having_been_seen_there_it_is_unknown() {
    let world = World::with_limits(hasty());
    let herdr = world.herdr();
    world.agent_in_herdr("reviewer");
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown");
    }
    // Nor does it count that another herdr showed it.
    let other_socket = world.root().join("other.sock");
    let other = FakeHerdr::new(&other_socket);
    other.list([claude(SESSION, "w1:p1", "idle")]);
    let reviewer = world.claude(SESSION);
    reviewer
        .clone()
        .in_herdr(&other_socket)
        .run(&["register"])
        .ok();
    world.assert_state("reviewer", "in herdr");
    reviewer
        .clone()
        .in_herdr(&world.herdr_socket())
        .run(&["inbox"])
        .ok();
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown");
    }
    assert!(herdr.requests() > 0);
    // Nor that its herdr showed it before it ran a command outside.
    reviewer.in_herdr(&other_socket).run(&["register"]).ok();
    world.claude(SESSION).run(&["inbox"]).ok();
    other.list([]);
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown");
    }
}

#[test]
fn without_an_answer_it_is_unknown() {
    let world = World::with_limits(hasty());
    let (herdr, _) = gone(&world);
    herdr.answer(|_| Some("{}".to_owned()));
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown");
    }
    herdr.recover();
    world.assert_state("reviewer", "unknown, not found in herdr");
    herdr.answer(|_| Some("{}".to_owned()));
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown, not found in herdr");
    }
}

#[test]
fn without_a_second_absence_long_enough_after_the_first_it_is_unknown() {
    let world = World::with_limits(Limits {
        absence: Duration::from_secs(600),
        ..Limits::default()
    });
    let (_herdr, _) = gone(&world);
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown, not found in herdr");
    }
}

#[test]
fn a_sighting_between_the_absences_starts_over() {
    let world = World::with_limits(hasty());
    let (herdr, reviewer) = gone(&world);
    world.assert_state("reviewer", "unknown, not found in herdr");
    herdr.list([claude(SESSION, "w1:p1", "idle")]);
    world.assert_state("reviewer", "in herdr");
    herdr.list([]);
    world.assert_state("reviewer", "unknown, not found in herdr");
    // So does a command.
    reviewer.run(&["inbox"]).ok();
    world.assert_state("reviewer", "unknown, not found in herdr");
    world.assert_state("reviewer", "Ended");
}

#[test]
fn no_state_of_a_session_that_herdr_shows_is_evidence() {
    let world = World::with_limits(hasty());
    let (herdr, _) = gone(&world);
    for state in ["done", "idle", "unknown", "blocked", "working", "new"] {
        herdr.list([claude(SESSION, "w1:p1", state)]);
        for _ in 0..3 {
            world.assert_state("reviewer", "in herdr");
        }
    }
    // Nor does the agent in its pane matter, if it is not known to be this Session.
    herdr.list([unidentified("w1:p1", "done")]);
    world.assert_state("reviewer", "unknown, not found in herdr");
}

#[test]
fn a_sighting_withdraws_it() {
    let world = World::with_limits(hasty());
    let (herdr, _) = ended(&world);
    herdr.list([claude(SESSION, "w2:p2", "idle")]);
    world.assert_state("reviewer", "in herdr");
    herdr.list([]);
    world.assert_state("reviewer", "unknown, not found in herdr");
}

#[test]
fn any_command_of_the_session_withdraws_it() {
    let world = World::with_limits(hasty());
    let (herdr, reviewer) = gone(&world);
    let planner = world.agent("planner");
    planner.request("reviewer", "Review it.");
    // Sending looked at it, which is not what this is about.
    reviewer.run(&["inbox"]).ok();
    let commands: &[(&[&str], i32)] = &[
        (&["register"], 0),
        (&["inbox"], 0),
        (&["read", "c1"], 0),
        (&["read", "c1.1"], 0),
        (&["send", "planner"], 0),
        (&["wait", "c1", "--timeout", "1s"], 3),
        (&["reply", "c1.1"], 0),
        // Refused ones too.
        (&["register", "--name", "other"], 1),
        (&["register", "--continue", "nobody"], 1),
        (&["read", "c9"], 1),
        (&["send", "nobody"], 1),
        (&["wait", "c9"], 1),
        (&["reply", "c1.1"], 1),
    ];
    for (args, code) in commands {
        world.assert_state("reviewer", "unknown, not found in herdr");
        world.assert_state("reviewer", "Ended");
        herdr.answer(|_| Some("{}".to_owned()));
        world.assert_state("reviewer", "Ended");
        let ran = reviewer.run_input(args, "Text.");
        assert_eq!(ran.code, *code, "{args:?}: {ran:?}");
        let state = world.state("reviewer").0;
        assert_eq!(state, "unknown", "{args:?}");
        herdr.recover();
    }
}

#[test]
fn what_was_observed_survives_a_restart_which_observes_nothing() {
    let mut world = World::with_limits(hasty());
    let (herdr, reviewer) = gone(&world);
    world.assert_state("reviewer", "unknown, not found in herdr");
    let before = herdr.requests();
    world.stop();
    world.start(hasty());
    world.assert_state("reviewer", "Ended");
    assert_eq!(herdr.requests(), before + 1);
    drop(herdr);
    world.stop();
    world.start(hasty());
    world.assert_state("reviewer", "Ended");
    reviewer.run(&["inbox"]).ok();
    world.assert_state("reviewer", "unknown");
}

#[test]
fn only_the_current_session_counts() {
    let world = World::with_limits(hasty());
    let (_herdr, _) = ended(&world);
    let next = world.claude("next");
    next.run(&["register", "--continue", "reviewer"]).ok();
    world.assert_state("reviewer", "unknown");
    // The Session that Ended may come back as another.
    world
        .claude(SESSION)
        .in_herdr(&world.herdr_socket())
        .run(&["register", "--continue", "reviewer"])
        .ok();
    world.assert_state("reviewer", "unknown");
}

#[test]
fn an_idle_daemon_and_a_restarted_one_ask_herdr_nothing() {
    let quick = Limits {
        absence: Duration::ZERO,
        check: Duration::from_millis(10),
        sign: Duration::from_millis(10),
        ..Limits::default()
    };
    let mut world = World::with_limits(quick);
    let (herdr, reviewer) = gone(&world);
    let planner = world.agent_in_herdr("planner");
    planner.request("reviewer", "Review it.");
    reviewer.request("planner", "And that.");
    // A wait that has ended leaves nothing behind.
    planner.start(&["wait", "c1.1"]).kill();
    world.until_waiting("planner", false);
    let quiet = |herdr: &FakeHerdr| {
        let before = herdr.requests();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(herdr.requests(), before);
    };
    quiet(&herdr);
    world.stop();
    world.start(quick);
    quiet(&herdr);
}

#[test]
fn a_command_given_while_herdr_is_asked_outweighs_its_answer() {
    let world = World::with_limits(hasty());
    let (herdr, reviewer) = gone(&world);
    herdr.before_answering(move |_| {
        reviewer.run(&["inbox"]).ok();
    });
    for _ in 0..3 {
        world.assert_state("reviewer", "unknown");
    }
}
