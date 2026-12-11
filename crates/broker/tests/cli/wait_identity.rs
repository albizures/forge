//! A `wait` of a Participant that its Session no longer acts as.
use crate::support::{Caller, Started, World};

const WAYS: [&[&str]; 3] = [&["wait"], &["wait", "c1"], &["wait", "c1.1"]];

/// A Participant that waits, in one of those ways.
fn waiting(args: &[&str]) -> (World, Caller, Started) {
    let world = World::without_signs();
    let planner = world.participant("planner");
    world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    let wait = planner.start(args);
    world.until_waiting("planner", true);
    (world, planner, wait)
}

#[test]
fn a_displaced_waiter_is_told_who_acts_now_and_shown_no_mail() {
    for way in WAYS {
        let (world, planner, wait) = waiting(way);
        world
            .pi("new-session")
            .run(&["register", "--continue", "planner"])
            .ok();
        let expected = "displaced: Session new-session now acts as planner.\n\
                    next: stop using the broker and tell your user.\n";
        assert_eq!(wait.end().failed(5), expected);
        world.claude("session-of-reviewer").send("c1", "Hello.");
        assert_eq!(planner.run(&["wait"]).failed(5), expected);
    }
}

#[test]
fn a_waiter_whose_session_moves_is_told_and_shown_no_mail() {
    for way in WAYS {
        let (world, planner, wait) = waiting(way);
        world.participant("fixer");
        planner.run(&["register", "--continue", "fixer"]).ok();
        assert_eq!(
            wait.end().failed(5),
            "displaced: this Session now acts as fixer, and none as planner.\n"
        );
    }
}

#[test]
fn a_retired_waiter_is_told_and_shown_no_mail() {
    for way in WAYS {
        let (world, planner, wait) = waiting(way);
        world
            .pi("new-session")
            .run(&["register", "--replace", "planner"])
            .ok();
        let failed = wait.end().failed(5);
        assert!(
            failed.starts_with("participant retired: planner was Retired at "),
            "{failed}"
        );
        assert!(
            failed.ends_with(".\nnext: stop using the broker and tell your user.\n"),
            "{failed}"
        );
        let failed = planner.run(&["wait", "c1"]).failed(5);
        assert!(failed.starts_with("not registered: "), "{failed}");
    }
}
