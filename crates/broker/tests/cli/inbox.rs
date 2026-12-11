//! The Inbox.
use crate::support::World;

#[test]
fn it_lists_unread_conversations_and_never_advances() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    let fixer = world.participant("fixer");
    assert_eq!(
        planner.run(&["inbox"]).ok(),
        "you are planner\n\nunread: none\n\nyou owe a Reply: none\n\nyou await a Reply: none\n"
    );
    reviewer.send("planner", "\n  First line.\nSecond line.");
    reviewer.send("c1", "Another.");
    planner.send("reviewer", "My own.");
    fixer.send("planner", &"é".repeat(61));
    fixer.send("planner", &"é".repeat(60));
    let expected = format!(
        "you are planner\n\n\
         unread, see with: forge-broker read <conversation>\n\
         \u{20} c1  reviewer  2 unread  \"First line.\"\n\
         \u{20} c3  fixer     1 unread  \"{}…\"\n\
         \u{20} c4  fixer     1 unread  \"{}\"\n\n\
         you owe a Reply: none\n\n\
         you await a Reply: none\n",
        "é".repeat(59),
        "é".repeat(60)
    );
    assert_eq!(planner.run(&["inbox"]).ok(), expected);
    assert_eq!(planner.run(&["inbox"]).ok(), expected);
    for conversation in ["c1", "c3", "c4"] {
        let printed = planner.run(&["read", conversation]).ok();
        assert!(printed.starts_with("--- "), "{printed}");
    }
    assert!(planner.run(&["inbox"]).ok().contains("\nunread: none\n"));
}

#[test]
fn it_stops_at_20_rows() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    for number in 1..=21 {
        reviewer.send("planner", &format!("Number {number}."));
    }
    let listed = planner.run(&["inbox"]).ok();
    assert_eq!(listed.matches(" unread  ").count(), 20, "{listed}");
    assert!(listed.contains("\"\n  and 1 more; add --all\n"), "{listed}");
    let all = planner.run(&["inbox", "--all"]).ok();
    assert_eq!(all.matches(" unread  ").count(), 21, "{all}");
    assert!(!all.contains("more"), "{all}");
    // So does the note about the Conversations two Participants share, which names the latest.
    let sent = reviewer.run_input(&["send", "planner"], "Hello.").ok();
    assert!(
        sent.contains("note: you also share c2, c3, ") && sent.contains(", c21 and 1 earlier with"),
        "{sent}"
    );
}

#[test]
fn a_preview_cannot_imitate_a_row() {
    let world = World::new();
    let planner = world.participant("planner");
    world
        .participant("reviewer")
        .send("planner", "One\r  c9  owner\u{1b}[1G\u{2028}x");
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        listed.contains("\"One\\r  c9  owner\\u{1b}[1G\\u{2028}x\"\n"),
        "{listed}"
    );
}

#[test]
fn it_lists_requests_owed_and_awaited() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    let fixer = world.participant("fixer");
    planner.request("reviewer", "\nReview it.\nAll of it.");
    reviewer.run(&["read", "c1"]).ok();
    fixer.request("reviewer", "Fix\r  c9.9  it.");
    reviewer.request("c1", &"é".repeat(61));
    reviewer.send("c1", "No Request.");
    let expected = format!(
        "you are reviewer\n\n\
         unread, see with: forge-broker read <conversation>\n\
         \u{20} c2  fixer  1 unread  \"Fix\\r  c9.9  it.\"\n\n\
         you owe a Reply, with: forge-broker reply <request>\n\
         \u{20} c1.1  planner  TIME  \"Review it.\"\n\
         \u{20} c2.1  fixer    TIME  \"Fix\\r  c9.9  it.\"  [unread]\n\n\
         you await a Reply, with: forge-broker wait <request> --timeout 12h (run in the background)\n\
         \u{20} c1.2  planner  TIME  \"{}…\"\n",
        "é".repeat(59)
    );
    assert_eq!(timeless(&reviewer.run(&["inbox"]).ok()), expected);
    // Reading a Request hides no debt.
    reviewer.run(&["read", "c2"]).ok();
    let read = timeless(&reviewer.run(&["inbox"]).ok());
    assert!(
        read.contains("\n  c2.1  fixer    TIME  \"Fix\\r  c9.9  it.\"\n"),
        "{read}"
    );
    // A Reply settles, whether it says ok or failed and whether it was read or not.
    reviewer.run_input(&["reply", "c1.1"], "None found.").ok();
    reviewer
        .run_input(&["reply", "c2.1", "--failed"], "No access.")
        .ok();
    planner.run(&["read", "c1"]).ok();
    planner.run_input(&["reply", "c1.2"], "Yes.").ok();
    let settled = reviewer.run(&["inbox"]).ok();
    assert!(
        settled.ends_with("\n\nyou owe a Reply: none\n\nyou await a Reply: none\n"),
        "{settled}"
    );
}

#[test]
fn its_lists_of_requests_stop_at_20_rows_too() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Number 1.");
    for number in 2..=22 {
        planner.request("c1", &format!("Number {number}."));
    }
    reviewer.run(&["read", "c1"]).ok();
    for (participant, heading) in [
        (&reviewer, "you owe a Reply"),
        (&planner, "you await a Reply"),
    ] {
        let listed = participant.run(&["inbox"]).ok();
        let rows = listed.split(heading).nth(1).unwrap();
        assert!(rows.contains("Number 1.") && rows.contains("Number 20."));
        assert!(
            rows.contains("\"Number 20.\"\n  and 2 more; add --all\n"),
            "{rows}"
        );
        let all = participant.run(&["inbox", "--all"]).ok();
        assert!(all.contains("\"Number 22.\"\n"), "{all}");
        assert!(!all.contains("more"), "{all}");
    }
}

/// Hides the time in each row of a Request.
fn timeless(listed: &str) -> String {
    listed
        .split_inclusive('\n')
        .map(|line| match line.split_once("  \"") {
            Some((row, rest)) if row.starts_with("  c") && !row.ends_with(" unread") => {
                let (row, time) = row.rsplit_once("  ").unwrap();
                assert!(time.len() >= 5 && time.contains(':'), "{line}");
                format!("{row}  TIME  \"{rest}")
            }
            _ => line.to_owned(),
        })
        .collect()
}

#[test]
fn it_needs_a_participant() {
    let world = World::new();
    assert_eq!(
        world.claude("s1").run(&["inbox"]).failed(5),
        "not registered: this Session has no Name.\n\
         next: forge-broker register --name <name>\n"
    );
    let failed = world.person().run(&["inbox"]).failed(5);
    assert!(failed.starts_with("no identity: "), "{failed}");
}
