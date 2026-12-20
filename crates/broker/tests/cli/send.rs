//! Sending Messages.
use crate::support::World;

#[test]
fn sending_to_a_name_opens_a_conversation_each_time() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    world.participant("other");
    assert_eq!(
        planner.run_input(&["send", "reviewer"], "Hello.\n").ok(),
        "sent c1.1 to reviewer, opening Conversation c1\n\
         reviewer is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
    assert_eq!(
        planner.run_input(&["send", "other"], "Hello.\n").ok(),
        "sent c2.1 to other, opening Conversation c2\n\
         other is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
    assert_eq!(
        planner.run_input(&["send", "reviewer"], "Hello.\n").ok(),
        "sent c3.1 to reviewer, opening Conversation c3\n\
         note: you also share c1 with reviewer; to continue one, send to it instead of the Name.\n\
         reviewer is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
    // Whoever opened them.
    assert_eq!(
        world
            .claude("session-of-reviewer")
            .run_input(&["send", "planner"], "Hello.\n")
            .ok(),
        "sent c4.1 to planner, opening Conversation c4\n\
         note: you also share c1, c3 with planner; to continue one, send to it instead of the Name.\n\
         planner is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
}

#[test]
fn sending_to_oneself_or_to_nobody_is_refused() {
    let world = World::new();
    let planner = world.participant("planner");
    assert_eq!(
        planner.run_input(&["send", "planner"], "Hello.").failed(1),
        "refused: you cannot send to yourself.\n"
    );
    assert_eq!(
        planner.run_input(&["send", "nobody"], "Hello.").failed(1),
        "refused: nobody is called nobody. forge-broker participants lists Names.\n"
    );
    world.participant("reviewer");
    assert_eq!(planner.send("reviewer", "Hello."), "c1.1");
}

#[test]
fn a_session_without_a_name_is_told_to_register() {
    let world = World::new();
    world.participant("reviewer");
    assert_eq!(
        world
            .claude("s1")
            .run_input(&["send", "reviewer"], "Hello.")
            .failed(5),
        "not registered: this Session has no Name.\n\
         next: forge-broker register --name <name>\n"
    );
    let failed = world
        .person()
        .run_input(&["send", "reviewer"], "Hello.")
        .failed(5);
    assert!(failed.starts_with("no identity: "), "{failed}");
}

#[test]
fn text_is_never_an_argument() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    for args in [
        &["send", "reviewer", "Hello."][..],
        &["send", "reviewer", "--message", "Hello."],
        &["send", "reviewer", "-m", "Hello."],
        // Nor is there more than one Recipient.
        &["send", "reviewer", "planner"],
        &["send"],
    ] {
        let usage = planner.run_input(args, "Hello.").failed(2);
        assert!(usage.starts_with("usage: "), "{args:?}: {usage}");
    }
    assert_eq!(planner.send("reviewer", "Hello."), "c1.1");
}

#[test]
fn a_body_that_is_empty_or_too_long_or_no_text_is_refused() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    let file = world.root().join("body");
    let empty = "refused: the Body is empty. Give it on stdin with a quoted heredoc (<<'EOF'), \
                 or with --file <path>.\n";
    let long = "refused: the Body is over the limit of 16384 bytes. Write it to a file and send \
                its absolute path.\n";
    let no_text = "refused: the Body is not UTF-8 text.\n";
    let mut cut = "é".repeat(8192).into_bytes();
    cut.pop();
    let cases: [(Vec<u8>, &str); 7] = [
        (vec![], empty),
        (b" \n\t\n".to_vec(), empty),
        (vec![b'a'; 16 * 1024 + 1], long),
        (vec![b'a'; 1024 * 1024], long),
        (vec![b'\n'; 16 * 1024 + 1], long),
        (b"\xff\xfe".to_vec(), no_text),
        (cut, no_text),
    ];
    for (body, expected) in cases {
        std::fs::write(&file, &body).unwrap();
        assert_eq!(
            planner.run_input(&["send", "reviewer"], &body).failed(1),
            expected
        );
        assert_eq!(
            planner
                .run(&["send", "reviewer", "--file", file.to_str().unwrap()])
                .failed(1),
            expected
        );
    }
    // Nothing was stored, so this is the first.
    let longest = "é".repeat(8192);
    assert_eq!(planner.send("reviewer", &longest), "c1.1");
}

#[test]
fn text_may_come_from_a_file() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    std::fs::write(world.root().join("work/body.md"), "From the file.\n").unwrap();
    planner
        .run_input(&["send", "reviewer", "--file", "body.md"], "Not this.")
        .ok();
    let refused = planner
        .run(&["send", "reviewer", "--file", "missing.md"])
        .failed(1);
    assert!(
        refused.starts_with("refused: missing.md cannot be read ("),
        "{refused}"
    );
    planner.run(&["send", "reviewer", "--file", "."]).failed(1);
    assert_eq!(planner.send("reviewer", "Hello."), "c2.1");
}
