//! The Inbox.
use crate::support::World;

#[test]
fn it_lists_unread_conversations_and_never_advances() {
    let world = World::new();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    let fixer = world.agent("fixer");
    assert_eq!(
        planner.run(&["inbox"]).ok(),
        "you are planner\n\nunread: none\n"
    );
    reviewer.send("planner", "\n  First line.\nSecond line.");
    reviewer.send("c1", "Another.");
    planner.send("reviewer", "My own.");
    fixer.send("planner", &"é".repeat(61));
    fixer.send("planner", &"é".repeat(60));
    let expected = format!(
        "you are planner\n\n\
         unread, see with: broker read <conversation>\n\
         \u{20} c1  reviewer  2 unread  \"First line.\"\n\
         \u{20} c3  fixer     1 unread  \"{}…\"\n\
         \u{20} c4  fixer     1 unread  \"{}\"\n",
        "é".repeat(59),
        "é".repeat(60)
    );
    assert_eq!(planner.run(&["inbox"]).ok(), expected);
    assert_eq!(planner.run(&["inbox"]).ok(), expected);
    for conversation in ["c1", "c3", "c4"] {
        let printed = planner.run(&["read", conversation]).ok();
        assert!(printed.starts_with("--- "), "{printed}");
    }
    assert!(planner.run(&["inbox"]).ok().ends_with("unread: none\n"));
}

#[test]
fn it_stops_at_20_rows() {
    let world = World::new();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    for number in 1..=21 {
        reviewer.send("planner", &format!("Number {number}."));
    }
    let listed = planner.run(&["inbox"]).ok();
    assert_eq!(listed.matches(" unread  ").count(), 20, "{listed}");
    assert!(
        listed.ends_with("\"\n  and 1 more; add --all\n"),
        "{listed}"
    );
    let all = planner.run(&["inbox", "--all"]).ok();
    assert_eq!(all.matches(" unread  ").count(), 21, "{all}");
    assert!(!all.contains("more"), "{all}");
    // So does the note about the Conversations two Agents share, which names the latest.
    let sent = reviewer.run_input(&["send", "planner"], "Hello.").ok();
    assert!(
        sent.contains("note: you also share c2, c3, ") && sent.contains(", c21 and 1 earlier with"),
        "{sent}"
    );
}

#[test]
fn a_preview_cannot_imitate_a_row() {
    let world = World::new();
    let planner = world.agent("planner");
    world
        .agent("reviewer")
        .send("planner", "One\r  c9  owner\u{1b}[1G\u{2028}x");
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        listed.ends_with("\"One\\r  c9  owner\\u{1b}[1G\\u{2028}x\"\n"),
        "{listed}"
    );
}

#[test]
fn it_needs_an_agent() {
    let world = World::new();
    assert_eq!(
        world.claude("s1").run(&["inbox"]).failed(5),
        "not registered: this Session has no Name.\n\
         next: broker register --name <name>\n"
    );
    let failed = world.person().run(&["inbox"]).failed(5);
    assert!(failed.starts_with("no identity: "), "{failed}");
}
