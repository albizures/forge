//! Conversations and Calls with a Retired Participant.
use crate::support::{Caller, Proxy, World, untimed};

/// A World in which `planner` and `reviewer` each owe the other a Reply in c1, all is read, and
/// `reviewer` is then Retired. Returns `planner` and the new `reviewer`.
fn retired() -> (World, Caller, Caller) {
    let world = World::new();
    let planner = world.participant("planner");
    let old = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    old.request("c1", "Which branch?");
    for participant in [&planner, &old] {
        participant.run(&["read", "c1"]).ok();
    }
    let new = replace(&world, "reviewer");
    (world, planner, new)
}

fn replace(world: &World, name: &str) -> Caller {
    let new = world.claude(&format!("new-session-of-{name}"));
    new.run(&["register", "--replace", name]).ok();
    new
}

/// Asserts that it was refused since the Recipient is Retired.
#[track_caller]
fn assert_retired(refused: &str, name: &str) {
    let time = refused
        .strip_prefix(&format!("recipient retired: {name} was Retired at "))
        .and_then(|rest| rest.strip_suffix(".\n"))
        .expect(refused);
    assert!(time.len() >= 5 && time.contains(':'), "{refused}");
}

#[test]
fn nobody_sends_or_replies_to_a_retired_participant() {
    let (_world, planner, new) = retired();
    for args in [
        &["send", "c1"][..],
        &["send", "c1", "--request"],
        &["reply", "c1.2"],
        &["reply", "c1.2", "--failed"],
    ] {
        let refused = planner.run_input(args, "Hello.").failed(1);
        assert_retired(&refused, "reviewer");
    }
    // Nothing was stored, it stays readable, and the new holder of the Name has no part in it.
    let printed = untimed(&planner.run(&["read", "c1", "--from", "1"]).ok());
    assert_eq!(
        printed,
        "--- c1.1  Request from planner  TIME\n  Review it.\n\n\
         --- c1.2  Request from reviewer  TIME\n  Which branch?\n\n"
    );
    assert_eq!(
        new.run(&["read", "c1"]).failed(1),
        "refused: you are not a Participant of c1.\n"
    );
    assert_eq!(
        planner.run_input(&["send", "reviewer"], "Hello.").ok(),
        "sent c2.1 to reviewer, opening Conversation c2\n\
         reviewer is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
}

#[test]
fn what_a_retired_participant_sent_is_still_read() {
    let world = World::new();
    let planner = world.participant("planner");
    world
        .participant("reviewer")
        .request("planner", "Which branch?");
    replace(&world, "reviewer");
    // A Reply is refused for this reason, not for what is unread.
    let refused = planner.run_input(&["reply", "c1.1"], "feat/x.").failed(1);
    assert_retired(&refused, "reviewer");
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        listed.contains("\n  c1  reviewer  1 unread  \"Which branch?\"\n"),
        "{listed}"
    );
    assert_eq!(
        untimed(&planner.run(&["read", "c1"]).ok()),
        "--- c1.1  Request from reviewer  TIME\n  Which branch?\n\n"
    );
    assert_eq!(
        planner.run(&["read", "c1"]).ok(),
        "nothing unread in c1 (forge-broker read c1 --from 1 reprints all)\n"
    );
}

#[test]
fn the_lists_leave_out_what_cannot_be_settled_and_count_what_will_not_be() {
    let (world, planner, new) = retired();
    assert_eq!(
        planner.run(&["inbox"]).ok(),
        "you are planner\n\n\
         unread: none\n\n\
         you owe a Reply: none\n\n\
         you await a Reply: none\n\
         \u{20} and 1 whose Recipient is Retired; add --retired\n"
    );
    let listed = planner.run(&["inbox", "--retired"]).ok();
    let (rest, row) = listed.split_once("\n  c1.1  reviewer  ").expect(&listed);
    assert_eq!(
        rest,
        "you are planner\n\n\
         unread: none\n\n\
         you owe a Reply: none\n\n\
         you await a Reply: none\n\n\
         will not be answered, as the Recipient is Retired; the full text: forge-broker read <request>"
    );
    assert!(row.ends_with("  \"Review it.\"\n"), "{row}");
    // The new Participant has nothing to do with it, and the Retired one's Session is no Participant.
    let listed = new.run(&["inbox", "--retired"]).ok();
    assert!(
        listed.ends_with("\n\nyou owe a Reply: none\n\nyou await a Reply: none\n"),
        "{listed}"
    );
    let failed = world
        .claude("session-of-reviewer")
        .run(&["inbox", "--retired"])
        .failed(5);
    assert!(failed.starts_with("not registered: "), "{failed}");
    // Those that will be answered are listed as ever.
    planner.request("reviewer", "Take over.");
    for args in [&["inbox"][..], &["inbox", "--retired"]] {
        let listed = planner.run(args).ok();
        assert!(
            listed.contains("\nyou await a Reply, with: forge-broker wait <request> --timeout 30m (run in the background)\n  c2.1  reviewer  "),
            "{listed}"
        );
    }
    let listed = new.run(&["inbox"]).ok();
    assert!(
        listed.contains("\nyou owe a Reply, with: forge-broker reply <request>\n  c2.1  planner  "),
        "{listed}"
    );
}

#[test]
fn retired_lists_every_row() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    planner.request("reviewer", "Number 1.");
    for number in 2..=21 {
        planner.request("c1", &format!("Number {number}."));
    }
    replace(&world, "reviewer");
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        listed.ends_with("\n  and 21 whose Recipient is Retired; add --retired\n"),
        "{listed}"
    );
    let listed = planner.run(&["inbox", "--retired"]).ok();
    assert!(listed.ends_with("\"Number 21.\"\n"), "{listed}");
}

#[test]
fn what_was_stored_before_its_recipient_retired_is_not_refused_by_the_retry() {
    for (name, args, expected) in [
        (
            "send",
            &["send", "c1"][..],
            "sent c1.2 to planner\nunknown whether planner was waiting for this.\n",
        ),
        (
            "reply",
            &["reply", "c1.1"],
            "replied c1.2 to c1.1 (ok); this is final\n\
             unknown whether planner was waiting for this.\n\
             next: forge-broker inbox\n",
        ),
    ] {
        let world = World::new();
        let planner = world.participant("planner");
        let reviewer = world.participant("reviewer");
        planner.request("reviewer", "Review it.");
        reviewer.run(&["read", "c1"]).ok();
        let socket = world.side_socket(name);
        let daemon = world.socket();
        let new = world.claude("new");
        let proxy = Proxy::route(&socket, 1, move |before| {
            if before == 1 {
                new.run(&["register", "--replace", "planner"]).ok();
            }
            daemon.clone()
        });
        let done = reviewer.through(&socket).run_input(args, "Done.");
        assert_eq!(done.ok(), expected);
        assert_eq!(proxy.requests(), 2);
    }
}
