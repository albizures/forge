//! What a `wait` returns on.
use crate::support::{Caller, World};

/// Registers two Participants, and has the first send the second a Request, which it reads.
fn asked(world: &World) -> (Caller, Caller) {
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    (planner, reviewer)
}

#[test]
fn a_request_returns_on_its_reply() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    reviewer
        .run_input(&["reply", "c1.1", "--failed"], "Secret answer.")
        .ok();
    let expected = "reply: c1.2 from reviewer answers c1.1 (failed)\n\
                    next: forge-broker read c1\n";
    assert_eq!(wait.end().ok(), expected);
    // It moved nothing, so it returns the same again.
    assert_eq!(planner.run(&["wait", "c1.1"]).ok(), expected);
    let inbox = planner.run(&["inbox"]).ok();
    assert!(inbox.contains("1 unread  \"Secret answer.\""), "{inbox}");
    planner.run(&["read", "c1"]).ok();
    assert_eq!(
        planner.run(&["wait", "c1.1"]).ok(),
        "settled: c1.1 was answered by c1.2 (failed), already read\n"
    );
}

#[test]
fn a_request_returns_on_any_mail_in_its_conversation() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    // Mail elsewhere does not end it, and what its own side does neither.
    reviewer.send("planner", "Something else.");
    planner.send("c1", "Soon?");
    world.until_waiting("planner", true);
    reviewer.request("c1", "Which branch?");
    let expected = "mail: c1.3 from reviewer (Request)\nnext: forge-broker read c1\n";
    assert_eq!(wait.end().ok(), expected);
    reviewer.send("c1", "I mean it.");
    assert_eq!(
        planner.run(&["wait", "c1.1"]).ok(),
        "mail: c1.3 from reviewer (Request)\n\
         mail: c1.4 from reviewer\n\
         next: forge-broker read c1\n"
    );
}

#[test]
fn a_conversation_returns_only_on_unread_messages() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    planner.run(&["read", "c1"]).ok();
    // The Recipient of a Request waits on its Conversation, too.
    let waits = [&planner, &reviewer].map(|caller| caller.start(&["wait", "c1"]));
    world.until_waiting("planner", true);
    world.until_waiting("reviewer", true);
    // Neither its settled Call nor a Retired Participant elsewhere ends it.
    planner.send("c1", "Thanks.");
    let [planners, reviewers] = waits;
    assert_eq!(
        reviewers.end().ok(),
        "mail: c1.3 from planner\nnext: forge-broker read c1\n"
    );
    world.until_waiting("planner", true);
    reviewer.send("c1", "Welcome.");
    assert_eq!(
        planners.end().ok(),
        "mail: c1.4 from reviewer\nnext: forge-broker read c1\n"
    );
}

#[test]
fn no_target_returns_on_any_mail() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    let wait = planner.start(&["wait"]);
    world.until_waiting("planner", true);
    world.participant("fixer").send("planner", "Hello.");
    assert_eq!(
        wait.end().ok(),
        "mail: c2.1 from fixer\nnext: forge-broker read c2\n"
    );
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    assert_eq!(
        planner.run(&["wait"]).ok(),
        "reply: c1.2 from reviewer answers c1.1 (ok)\n\
         mail: c2.1 from fixer\n\
         next: forge-broker read c1, then forge-broker read c2\n"
    );
}

#[test]
fn several_targets_are_shown_in_the_order_given() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    planner.request("reviewer", "Another.");
    planner.request("reviewer", "A third.");
    planner.send("reviewer", "Nothing comes of this.");
    for read in ["c2", "c3", "c4"] {
        reviewer.run(&["read", read]).ok();
    }
    for (reply, body) in [("c1.1", "One."), ("c2.1", "Two."), ("c3.1", "Three.")] {
        reviewer.run_input(&["reply", reply], body).ok();
    }
    planner.run(&["read", "c2"]).ok();
    assert_eq!(
        planner
            .run(&["wait", "c3", "c4", "c2.1", "c1.1", "c3.1"])
            .ok(),
        "reply: c3.2 from reviewer answers c3.1 (ok)\n\
         settled: c2.1 was answered by c2.2 (ok), already read\n\
         reply: c1.2 from reviewer answers c1.1 (ok)\n\
         next: forge-broker read c3, then forge-broker read c1\n"
    );
    // One that has nothing yet does not keep the others from returning.
    assert_eq!(
        planner.run(&["wait", "c4", "c2.1"]).ok(),
        "settled: c2.1 was answered by c2.2 (ok), already read\n"
    );
}

#[test]
fn a_long_list_is_cut() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    for _ in 0..22 {
        reviewer.send("c1", "Hello.");
    }
    let waited = planner.run(&["wait"]).ok();
    assert_eq!(waited.lines().count(), 22, "{waited}");
    assert!(
        waited.ends_with("mail: c1.21 from reviewer\nand 2 more\nnext: forge-broker read c1\n"),
        "{waited}"
    );
}

#[test]
fn only_a_requests_sender_waits_on_it() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    world.participant("other");
    planner.send("c1", "A plain Message.");
    let to_wait = "next: to wait for mail in c1, forge-broker wait c1\n";
    for (caller, target, refusal) in [
        (
            &reviewer,
            "c1.1",
            format!(
                "refused: c1.1 is a Request you received, and only its sender waits on it.\n{to_wait}"
            ),
        ),
        (
            &planner,
            "c1.2",
            format!("refused: c1.2 is not a Request.\n{to_wait}"),
        ),
        (&planner, "c1.9", "refused: no Message c1.9.\n".into()),
        (&planner, "c9.1", "refused: no Conversation c9.\n".into()),
        (&planner, "c9", "refused: no Conversation c9.\n".into()),
        (
            &planner,
            "reviewer",
            "refused: reviewer is not a reference such as c4 or c4.1.\n".into(),
        ),
        (
            &world.claude("session-of-other"),
            "c1.1",
            "refused: you are not a Participant of c1.\n".into(),
        ),
        (
            &world.claude("session-of-other"),
            "c1",
            "refused: you are not a Participant of c1.\n".into(),
        ),
    ] {
        assert_eq!(caller.run(&["wait", target]).failed(1), refusal);
        // Even if another target has something.
        assert_eq!(caller.run(&["wait", "c1", target]).code, 1);
    }
}

#[test]
fn only_a_participant_waits() {
    let world = World::without_signs();
    asked(&world);
    for args in [&["wait"][..], &["wait", "c1"]] {
        let failed = world.person().run(args).failed(5);
        assert!(failed.starts_with("no identity: "), "{failed}");
        let failed = world.claude("unknown").run(args).failed(5);
        assert!(failed.starts_with("not registered: "), "{failed}");
    }
    let failed = world.person().run(&["wait", "--operator"]).failed(2);
    assert!(failed.starts_with("usage: "), "{failed}");
}

#[test]
fn nothing_is_stored_of_a_wait() {
    let world = World::without_signs();
    let (planner, reviewer) = asked(&world);
    let stored = || std::fs::read(world.daemon_directory().join("broker.sqlite3")).unwrap();
    for way in [&["wait"][..], &["wait", "c1"], &["wait", "c1.1"]] {
        let wait = planner.start(&[way, &["--timeout", "1s"]].concat());
        world.until_waiting("planner", true);
        // That its Session was seen is, when it starts.
        let before = stored();
        assert_eq!(wait.end().code, 3);
        world.until_waiting("planner", false);
        assert_eq!(stored(), before);
        // Unless it ends, having found something.
        let wait = planner.start(way);
        world.until_waiting("planner", true);
        reviewer.send("c1", "Hello.");
        let after = stored();
        wait.end().ok();
        assert_eq!(stored(), after);
        planner.run(&["read", "c1"]).ok();
    }
}
