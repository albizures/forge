//! Requests and the Replies that settle them.
use crate::support::{Caller, Proxy, World, untimed};

#[test]
fn a_request_is_marked_and_may_open_or_continue_a_conversation() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    assert_eq!(
        planner
            .run_input(&["send", "reviewer", "--request"], "Review it.")
            .ok(),
        "sent c1.1 to reviewer as a Request, opening Conversation c1\n\
         reviewer is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker wait c1.1 --timeout 30m (run in the background)\n"
    );
    assert_eq!(
        planner
            .run_input(&["send", "c1", "--request"], "And this.")
            .ok(),
        "sent c1.2 to reviewer as a Request\n\
         reviewer is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker wait c1.2 --timeout 30m (run in the background)\n"
    );
    reviewer.send("c1", "Both?");
    assert_eq!(
        reviewer
            .run_input(&["send", "c1", "--request"], "Where is it?")
            .ok(),
        "sent c1.4 to planner as a Request\n\
         planner is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker read c1 (2 unread), then forge-broker wait c1.4 --timeout 30m (run in the background)\n"
    );
    let printed = untimed(&world.person().run(&["read", "c1", "--operator"]).ok());
    assert_eq!(
        printed,
        "--- c1.1  Request from planner  TIME\n  Review it.\n\n\
         --- c1.2  Request from planner  TIME\n  And this.\n\n\
         --- c1.3  Message from reviewer  TIME\n  Both?\n\n\
         --- c1.4  Request from reviewer  TIME\n  Where is it?\n\n"
    );
}

#[test]
fn a_reply_settles_its_call_with_an_outcome() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    planner.request("c1", "And this.");
    reviewer.run(&["read", "c1"]).ok();
    // Any of them, not the latest.
    assert_eq!(
        reviewer.run_input(&["reply", "c1.1"], "None found.").ok(),
        "replied c1.3 to c1.1 (ok); this is final\n\
         planner is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker inbox\n"
    );
    std::fs::write(world.root().join("work/why.md"), "No access.\n").unwrap();
    assert_eq!(
        reviewer
            .run(&["reply", "c1.2", "--failed", "--file", "why.md"])
            .ok(),
        "replied c1.4 to c1.2 (failed); this is final\n\
         planner is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker inbox\n"
    );
    assert_eq!(
        untimed(&planner.run(&["read", "c1"]).ok()),
        "--- c1.3  Reply to c1.1 (ok) from reviewer  TIME\n  None found.\n\n\
         --- c1.4  Reply to c1.2 (failed) from reviewer  TIME\n  No access.\n\n"
    );
}

#[test]
fn several_calls_are_open_at_once_in_both_directions() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "First.");
    reviewer.request("c1", "Second.");
    planner.request("c1", "Third.");
    for participant in [&planner, &reviewer] {
        participant.run(&["read", "c1"]).ok();
    }
    reviewer.run_input(&["reply", "c1.3"], "Done.").ok();
    planner.run(&["read", "c1"]).ok();
    planner.run_input(&["reply", "c1.2"], "Done.").ok();
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    assert!(
        planner
            .run(&["read", "c1"])
            .ok()
            .starts_with("--- c1.6  Reply to c1.1 (ok) from reviewer")
    );
}

#[test]
fn a_question_may_come_before_the_reply_which_waits_for_the_answer_to_be_read() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    let unread = |count: usize| {
        format!(
            "refused: you have {count} unread in c1, which may change your Reply.\n\
             next: forge-broker read c1\n"
        )
    };
    // Not even the Request was read.
    assert_eq!(
        reviewer.run_input(&["reply", "c1.1"], "Done.").failed(1),
        unread(1)
    );
    reviewer.run(&["read", "c1"]).ok();
    reviewer.send("c1", "Which branch?");
    planner.run(&["read", "c1"]).ok();
    planner.send("c1", "feat/x.");
    planner.send("c1", "Not feat/y.");
    assert_eq!(
        reviewer.run_input(&["reply", "c1.1"], "Done.").failed(1),
        unread(2)
    );
    reviewer.run(&["read", "c1"]).ok();
    // What is unread elsewhere is not in the way.
    planner.send("reviewer", "Something else.");
    // Nothing was stored by those refused.
    assert!(
        reviewer
            .run_input(&["reply", "c1.1"], "Done.")
            .ok()
            .starts_with("replied c1.5 to c1.1 (ok)")
    );
}

#[test]
fn only_the_recipient_replies_and_only_to_a_request() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    let other = world.participant("other");
    planner.request("reviewer", "Review it.");
    planner.send("c1", "Not urgent.");
    reviewer.run(&["read", "c1"]).ok();
    let refused =
        |caller: &Caller, target: &str| caller.run_input(&["reply", target], "Done.").failed(1);
    assert_eq!(
        refused(&reviewer, "c1.2"),
        "refused: c1.2 is not a Request.\nnext: to answer it, forge-broker send c1\n"
    );
    assert_eq!(
        refused(&planner, "c1.1"),
        "refused: c1.1 is your own Request.\n"
    );
    assert_eq!(
        refused(&other, "c1.1"),
        "refused: you are not a Participant of c1.\n"
    );
    assert_eq!(refused(&reviewer, "c1.9"), "refused: no Message c1.9.\n");
    assert_eq!(refused(&reviewer, "c9.1"), "refused: no Conversation c9.\n");
    assert_eq!(
        refused(&reviewer, "c1"),
        "refused: c1 is a Conversation; name the Request in it, such as c1.1.\n"
    );
    assert_eq!(
        refused(&reviewer, "planner"),
        "refused: planner is not a reference such as c4 or c4.1.\n"
    );
    // A Reply is neither a Request nor can it be made one.
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    planner.run(&["read", "c1"]).ok();
    assert_eq!(
        refused(&planner, "c1.3"),
        "refused: c1.3 is not a Request.\nnext: to answer it, forge-broker send c1\n"
    );
    for args in [
        &["reply", "c1.1", "--request"][..],
        &["reply", "c1.1", "--message", "Done."],
        &["reply", "c1.1", "Done."],
        &["reply"],
    ] {
        let usage = reviewer.run_input(args, "Done.").failed(2);
        assert!(usage.starts_with("usage: "), "{args:?}: {usage}");
    }
    assert_eq!(reviewer.send("c1", "More."), "c1.4");
}

#[test]
fn a_second_reply_is_refused_and_shows_the_first() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    reviewer
        .run_input(&["reply", "c1.1", "--failed"], "No\taccess.\r\nSorry.")
        .ok();
    // Whatever came since.
    planner.send("c1", "Try again.");
    assert_eq!(
        reviewer.run_input(&["reply", "c1.1"], "Done.").failed(1),
        "refused: c1.1 already has its Reply, c1.2 (failed): \"No\\taccess.\"\n\
         next: forge-broker read c1.2 prints it; to correct it, forge-broker send c1\n"
    );
    assert_eq!(reviewer.send("c1", "Done after all."), "c1.4");
}

#[test]
fn a_reply_needs_a_participant_and_a_body() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    for (body, expected) in [
        (" \n".to_owned(), "refused: the Body is empty."),
        (
            "a".repeat(16 * 1024 + 1),
            "refused: the Body is over the limit",
        ),
    ] {
        let refused = reviewer.run_input(&["reply", "c1.1"], body).failed(1);
        assert!(refused.starts_with(expected), "{refused}");
    }
    let failed = world
        .claude("s1")
        .run_input(&["reply", "c1.1"], "Done.")
        .failed(5);
    assert!(failed.starts_with("not registered: "), "{failed}");
    let failed = world
        .person()
        .run_input(&["reply", "c1.1"], "Done.")
        .failed(5);
    assert!(failed.starts_with("no identity: "), "{failed}");
    let replied = reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    assert!(replied.starts_with("replied c1.2 "), "{replied}");
}

#[test]
fn of_two_racing_replies_one_is_stored_and_the_other_shows_it() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    for number in 1..=8 {
        let conversation = format!("c{number}");
        let target = planner.request("reviewer", "Review it.");
        reviewer.run(&["read", &conversation]).ok();
        let [one, other] = std::thread::scope(|scope| {
            [["One.", "ok"], ["Other.", "failed"]]
                .map(|[body, outcome]| {
                    let mut args = vec!["reply", &target];
                    if outcome == "failed" {
                        args.push("--failed");
                    }
                    let reviewer = &reviewer;
                    scope.spawn(move || (reviewer.run_input(&args, body), body, outcome))
                })
                .map(|reply| reply.join().unwrap())
        });
        let (won, lost) = if one.0.code == 0 {
            (one, other)
        } else {
            (other, one)
        };
        let stored = format!("{conversation}.2 ({}", won.2);
        assert!(won.0.ok().starts_with("replied "));
        let refused = lost.0.failed(1);
        assert!(
            refused.starts_with(&format!(
                "refused: {target} already has its Reply, {stored}): \"{}\"\n",
                won.1
            )),
            "{refused}"
        );
        let printed = planner.run(&["read", &conversation]).ok();
        assert_eq!(printed.matches("--- ").count(), 1, "{printed}");
    }
}

#[test]
fn a_reply_racing_an_incoming_message_is_stored_before_it_or_refused() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    for number in 1..=8 {
        let conversation = format!("c{number}");
        let target = planner.request("reviewer", "Review it.");
        reviewer.run(&["read", &conversation]).ok();
        let (replied, sent) = std::thread::scope(|scope| {
            let reply = scope.spawn(|| reviewer.run_input(&["reply", &target], "Done."));
            let send = scope.spawn(|| planner.send(&conversation, "Wait, it changed."));
            (reply.join().unwrap(), send.join().unwrap())
        });
        if replied.code == 0 {
            assert_eq!(sent, format!("{conversation}.3"));
        } else {
            assert_eq!(sent, format!("{conversation}.2"));
            let refused = replied.failed(1);
            assert!(
                refused.starts_with("refused: you have 1 unread in "),
                "{refused}"
            );
        }
    }
}

#[test]
fn a_message_that_arrives_once_the_reply_is_on_its_way_refuses_it() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    let target = planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    let socket = world.side_socket("proxy");
    let daemon = world.socket();
    // The CLI has done all it does before its one request to the daemon.
    let _proxy = Proxy::route(&socket, 0, move |_| {
        planner.send("c1", "Wait, it changed.");
        daemon.clone()
    });
    let refused = reviewer
        .through(&socket)
        .run_input(&["reply", &target], "Done.")
        .failed(1);
    assert!(
        refused.starts_with("refused: you have 1 unread in c1"),
        "{refused}"
    );
}

#[test]
fn reading_names_the_replies_owed() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.request("c1", "Why?");
    planner.send("c1", "Not urgent.");
    planner.request("reviewer", "Elsewhere.");
    let owed = "you owe a Reply to c1.1\n\
                next: do it, then forge-broker reply c1.1; to ask first, forge-broker send c1, \
         then forge-broker wait c1 --timeout 30m (run in the background)\n";
    let message = "--- c1.1  Request from planner  TIME\n  Review it.\n\n";
    let rest = "--- c1.3  Message from planner  TIME\n  Not urgent.\n\n";
    assert_eq!(
        untimed(&reviewer.run(&["read", "c1"]).ok()),
        format!("{message}{rest}{owed}")
    );
    // Until it is answered, whether anything is unread or not.
    assert_eq!(
        reviewer.run(&["read", "c1"]).ok(),
        format!("nothing unread in c1 (forge-broker read c1 --from 1 reprints all)\n{owed}")
    );
    assert_eq!(
        untimed(&reviewer.run(&["read", "c1", "--from", "3"]).ok()),
        format!("{rest}{owed}")
    );
    // A single Message is printed alone, and the Operator owes nothing.
    assert_eq!(untimed(&reviewer.run(&["read", "c1.3"]).ok()), rest);
    let printed = world.person().run(&["read", "c1", "--operator"]).ok();
    assert!(!printed.contains("owe"), "{printed}");
    planner.request("c1", "And this.");
    let printed = reviewer.run(&["read", "c1"]).ok();
    assert!(
        printed.ends_with(
            "you owe a Reply to c1.1, c1.4\n\
             next: do it, then forge-broker reply c1.1; to ask first, forge-broker send c1, \
         then forge-broker wait c1 --timeout 30m (run in the background)\n"
        ),
        "{printed}"
    );
    for target in ["c1.1", "c1.4"] {
        reviewer.run_input(&["reply", target], "Done.").ok();
    }
    assert_eq!(
        reviewer.run(&["read", "c1"]).ok(),
        "nothing unread in c1 (forge-broker read c1 --from 1 reprints all)\n"
    );
}

#[test]
fn the_replies_owed_are_named_once_nothing_more_is_unread() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Number 1.");
    for number in 2..=21 {
        planner.request("c1", &format!("Number {number}."));
    }
    planner.send("c1", &"a".repeat(16 * 1024));
    planner.send("c1", &"b".repeat(16 * 1024));
    let first = reviewer.run(&["read", "c1"]).ok();
    assert!(
        first.ends_with("\n\nnext: 1 more unread, forge-broker read c1\n")
            && !first.contains("owe"),
        "{first}"
    );
    let last = reviewer.run(&["read", "c1"]).ok();
    assert!(
        last.contains("\nyou owe a Reply to c1.1, c1.2, ")
            && last.contains(", c1.20 and 1 more\nnext: do it, then forge-broker reply c1.1;"),
        "{last}"
    );
}
