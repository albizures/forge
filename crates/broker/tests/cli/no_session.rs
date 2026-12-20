//! Mail and Calls of a Participant while no Session acts as it, and of one that a new Session continues.
use crate::support::{Caller, Proxy, World, untimed};

/// Leaves `fixer` without a current Session, as its Session continues another Participant.
fn leave_fixer(world: &World, fixer: &Caller) {
    world.participant("abandoned");
    fixer.run(&["register", "--continue", "abandoned"]).ok();
}

const NOTE: &str =
    "note: fixer has no current Session; this is stored for one that continues fixer.\n";

#[test]
fn mail_to_a_participant_with_no_current_session_is_stored_and_the_sender_told() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    fixer.request("planner", "Which branch?");
    planner.run(&["read", "c1"]).ok();
    leave_fixer(&world, &fixer);
    assert_eq!(
        planner
            .run_input(&["send", "fixer", "--request"], "Fix it.")
            .ok(),
        format!(
            "sent c2.1 to fixer as a Request, opening Conversation c2\n\
             note: you also share c1 with fixer; to continue one, send to it instead of the Name.\n\
             {NOTE}"
        )
    );
    assert_eq!(
        planner.run_input(&["send", "c2"], "Soon.").ok(),
        format!("sent c2.2 to fixer\n{NOTE}")
    );
    assert_eq!(
        planner.run_input(&["reply", "c1.1"], "feat/x.").ok(),
        format!("replied c1.2 to c1.1 (ok); this is final\n{NOTE}next: forge-broker inbox\n")
    );
    // It awaits the Reply like any other, and the Session that left is shown none of it.
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        listed.contains("\nyou await a Reply, with: forge-broker wait <request> --timeout 30m (run in the background)\n  c2.1  fixer  "),
        "{listed}"
    );
    assert!(!listed.contains("Retired"), "{listed}");
    let listed = fixer.run(&["inbox"]).ok();
    assert!(
        listed.starts_with("you are abandoned\n\nunread: none\n\nyou owe a Reply: none\n"),
        "{listed}"
    );
    let new = world.pi("new");
    new.run(&["register", "--continue", "fixer"]).ok();
    assert_eq!(
        untimed(&new.run(&["read", "c1"]).ok()),
        "--- c1.2  Reply to c1.1 (ok) from planner  TIME\n  feat/x.\n\n"
    );
    assert!(new.run(&["read", "c2"]).ok().contains("  Fix it.\n"));
    assert_eq!(
        planner.run_input(&["send", "c2"], "Now.").ok(),
        "sent c2.3 to fixer\nfixer is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
}

#[test]
fn a_session_that_continues_a_participant_keeps_its_inbox_and_calls() {
    let world = World::new();
    let planner = world.participant("planner");
    let old = world.participant("fixer");
    planner.request("fixer", "Fix it.");
    old.request("c1", "Which branch?");
    old.run(&["read", "c1"]).ok();
    planner.send("c1", "Wait.");
    let before = old.run(&["inbox"]).ok();
    assert!(before.contains("\"Wait.\""), "{before}");
    let new = world.claude("after-clear");
    new.run(&["register", "--continue", "fixer"]).ok();
    assert_eq!(new.run(&["inbox"]).ok(), before);
    for args in [&["reply", "c1.1"][..], &["inbox"]] {
        let failed = old.run_input(args, "Done.").failed(5);
        assert!(failed.starts_with("displaced: "), "{failed}");
    }
    // Its Calls settle as if nothing had happened, on both sides.
    new.run(&["read", "c1"]).ok();
    new.run_input(&["reply", "c1.1"], "Done.").ok();
    planner.run(&["read", "c1"]).ok();
    planner.run_input(&["reply", "c1.2"], "feat/x.").ok();
    assert_eq!(
        untimed(&new.run(&["read", "c1"]).ok()),
        "--- c1.5  Reply to c1.2 (ok) from planner  TIME\n  feat/x.\n\n"
    );
    let after = new.run(&["inbox"]).ok();
    assert!(
        after.ends_with("unread: none\n\nyou owe a Reply: none\n\nyou await a Reply: none\n"),
        "{after}"
    );
}

#[test]
fn a_repeated_send_is_told_what_the_first_was() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    fixer.request("planner", "Which branch?");
    planner.run(&["read", "c1"]).ok();
    leave_fixer(&world, &fixer);
    for (name, args, done, next) in [
        ("send", &["send", "c1"][..], "sent c1.2 to fixer\n", ""),
        (
            "reply",
            &["reply", "c1.1"],
            "replied c1.3 to c1.1 (ok); this is final\n",
            "next: forge-broker inbox\n",
        ),
    ] {
        let socket = world.side_socket(name);
        let daemon = world.socket();
        let new = world.claude(&format!("for-{name}"));
        let fixer = fixer.clone();
        let proxy = Proxy::route(&socket, 1, move |before| {
            if before == 1 {
                new.run(&["register", "--continue", "fixer"]).ok();
            }
            daemon.clone()
        });
        let ran = planner.clone().through(&socket).run_input(args, "Hello.");
        assert_eq!(ran.ok(), format!("{done}{NOTE}{next}"));
        assert_eq!(proxy.requests(), 2);
        // Takes the Name, and leaves it again.
        fixer.run(&["register", "--continue", "fixer"]).ok();
        fixer.run(&["register", "--continue", "abandoned"]).ok();
    }
}
