//! How Conversations and Messages are kept.
use crate::support::{World, untimed};
use forge_broker::Limits;
use rusqlite::Connection;

fn database(world: &World) -> Connection {
    let connection = Connection::open(world.daemon_directory().join("broker.sqlite3")).unwrap();
    connection
        .pragma_update(None, "foreign_keys", true)
        .unwrap();
    connection
}

#[test]
fn messages_are_numbered_in_stored_order_under_concurrent_senders() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.send("reviewer", "Opening.");
    let mut sent: Vec<(String, String)> = std::thread::scope(|scope| {
        let senders: Vec<_> = (0..12)
            .map(|number| {
                let sender = if number % 2 == 0 { &planner } else { &reviewer };
                let body = format!("Body {number}.");
                scope.spawn(move || (sender.send("c1", &body), body))
            })
            .collect();
        senders
            .into_iter()
            .map(|sender| sender.join().unwrap())
            .collect()
    });
    sent.sort_by_key(|(reference, _)| reference[3..].parse::<u32>().unwrap());
    let references: Vec<&str> = sent
        .iter()
        .map(|(reference, _)| reference.as_str())
        .collect();
    let expected: Vec<String> = (2..=13).map(|number| format!("c1.{number}")).collect();
    assert_eq!(references, expected);
    // Both sides see the same sequence, which is the one the senders were told.
    // Only what each has unread, said after them, differs.
    let messages = |output: String| output.split("note: ").next().unwrap().to_owned();
    let seen = messages(planner.run(&["read", "c1", "--from", "2"]).ok());
    assert_eq!(
        seen,
        messages(reviewer.run(&["read", "c1", "--from", "2"]).ok())
    );
    let bodies: Vec<&str> = seen
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .collect();
    let told: Vec<&str> = sent.iter().map(|(_, body)| body.as_str()).collect();
    assert_eq!(bodies, told);
}

#[test]
fn racing_senders_open_different_conversations() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    let mut sent: Vec<String> = std::thread::scope(|scope| {
        let senders: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| planner.send("reviewer", "Hello.")))
            .collect();
        senders
            .into_iter()
            .map(|sender| sender.join().unwrap())
            .collect()
    });
    sent.sort();
    let expected: Vec<String> = (1..=8).map(|number| format!("c{number}.1")).collect();
    assert_eq!(sent, expected);
}

#[test]
fn conversation_numbers_are_never_reused() {
    let mut world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    planner.send("reviewer", "One.");
    planner.send("reviewer", "Two.");
    planner.run_input(&["send", "reviewer"], "").failed(1);
    world.stop();
    database(&world)
        .execute_batch(
            "DELETE FROM recipients WHERE conversation = 2;
             DELETE FROM messages WHERE conversation = 2;
             DELETE FROM conversation_participants WHERE conversation = 2;
             DELETE FROM conversations WHERE number = 2;",
        )
        .unwrap();
    world.start(Limits::default());
    assert_eq!(planner.send("reviewer", "Three."), "c3.1");
}

#[test]
fn mail_survives_a_restart_with_its_read_position() {
    let mut world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.send("reviewer", "One.");
    reviewer.run(&["read", "c1"]).ok();
    planner.send("c1", "Two.");
    world.stop();
    world.start(Limits::default());
    assert_eq!(
        untimed(&reviewer.run(&["read", "c1"]).ok()),
        "--- c1.2  Message from planner  TIME\n  Two.\n\n"
    );
}

#[test]
fn a_message_records_its_session_and_rows_hold_participants_and_recipients() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.send("reviewer", "One.");
    reviewer.send("c1", "Two.");
    // No command shows these.
    let database = database(&world);
    let rows = |sql: &str| -> Vec<String> {
        database
            .prepare(sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(
        rows(
            "SELECT session_id FROM messages JOIN sessions ON sessions.id = session ORDER BY number"
        ),
        ["session-of-planner", "session-of-reviewer"]
    );
    assert_eq!(
        rows(
            "SELECT name FROM conversation_participants JOIN participants ON participants.id = participant_id ORDER BY name"
        ),
        ["planner", "reviewer"]
    );
    assert_eq!(
        rows(
            "SELECT name FROM messages JOIN recipients ON message = messages.id
             JOIN participants ON participants.id = participant_id ORDER BY number"
        ),
        ["reviewer", "planner"]
    );
}

#[test]
fn anything_but_two_participants_and_one_recipient_is_refused() {
    let mut world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    world.participant("other");
    planner.send("reviewer", "One.");
    world.stop();
    // No command asks for this, so the database is what refuses it.
    let database = database(&world);
    let participant = |name: &str| format!("(SELECT id FROM participants WHERE name = '{name}')");
    let insert_message = format!(
        "INSERT INTO messages (id, conversation, number, sender, session, body, sent_at, sender_unread, kind)
         SELECT 'new', max(number), 1, {}, 1, 'Hello.', 0, 0, 'message' FROM conversations",
        participant("planner")
    );
    let cases = [
        (
            "a third Participant",
            format!(
                "INSERT INTO conversation_participants (conversation, participant_id) VALUES (1, {})",
                participant("other")
            ),
        ),
        (
            "one Participant",
            format!(
                "INSERT INTO conversations DEFAULT VALUES;
                 INSERT INTO conversation_participants (conversation, participant_id)
                 SELECT max(number), {} FROM conversations;
                 {insert_message}",
                participant("planner")
            ),
        ),
        (
            "a second Recipient",
            format!(
                "INSERT INTO recipients (message, conversation, participant_id, had_session)
                 SELECT id, 1, {}, 1 FROM messages",
                participant("planner")
            ),
        ),
        (
            "its sender as Recipient",
            format!(
                "DELETE FROM recipients;
                 INSERT INTO recipients (message, conversation, participant_id, had_session)
                 SELECT id, 1, {}, 1 FROM messages",
                participant("planner")
            ),
        ),
        (
            "a Recipient who is no Participant",
            format!(
                "DELETE FROM recipients;
                 INSERT INTO recipients (message, conversation, participant_id, had_session)
                 SELECT id, 1, {}, 1 FROM messages",
                participant("other")
            ),
        ),
        (
            "a sender who is no Participant",
            format!("UPDATE messages SET sender = {}", participant("other")),
        ),
    ];
    for (case, sql) in cases {
        let refused = database.execute_batch(&format!("BEGIN; {sql}"));
        database.execute_batch("ROLLBACK").unwrap();
        let error = refused.expect_err(case).to_string();
        assert!(
            error.contains("has two Participants")
                || error.contains("has one Recipient")
                || error.contains("FOREIGN KEY"),
            "{case}: {error}"
        );
    }
}

#[test]
fn anything_but_one_reply_by_its_recipient_to_a_request_is_refused() {
    let mut world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    for target in ["reviewer", "c1", "reviewer"] {
        planner.request(target, "Review it.");
    }
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    reviewer.send("c1", "Anything else?");
    world.stop();
    // The commands refuse all this too, so only the database shows that it does.
    let database = database(&world);
    let reply = |conversation: u32, number: u32, sender: &str, outcome: &str| {
        format!(
            "INSERT INTO messages (id, conversation, number, sender, session, body, sent_at,
                 sender_unread, kind, answers, outcome)
             SELECT 'new', 1, 9, participants.id, 1, 'Done.', 0, 0, 'reply', request.id, {outcome}
             FROM participants, messages AS request
             WHERE name = '{sender}' AND conversation = {conversation} AND number = {number}"
        )
    };
    let attempt = |sql: &str| {
        let done = database.execute_batch(&format!("BEGIN; {sql}"));
        database.execute_batch("ROLLBACK").unwrap();
        done.map_err(|error| error.to_string())
    };
    attempt(&reply(1, 2, "reviewer", "'ok'")).unwrap();
    for (sql, expected) in [
        (reply(1, 1, "reviewer", "'ok'"), "UNIQUE"),
        (reply(1, 2, "planner", "'ok'"), "FOREIGN KEY"),
        (reply(2, 1, "reviewer", "'ok'"), "FOREIGN KEY"),
        (reply(1, 4, "planner", "'ok'"), "answers a Request"),
        (reply(1, 3, "planner", "'ok'"), "answers a Request"),
        (reply(1, 2, "reviewer", "NULL"), "CHECK"),
        (reply(1, 2, "reviewer", "'done'"), "CHECK"),
        (
            reply(1, 2, "reviewer", "'ok'").replace("request.id,", "NULL,"),
            "CHECK",
        ),
        (
            reply(1, 2, "reviewer", "'ok'").replace("'reply'", "'request'"),
            "CHECK",
        ),
    ] {
        let refused = attempt(&sql).expect_err(&sql);
        assert!(refused.contains(expected), "{sql}: {refused}");
    }
}

#[test]
fn mail_follows_the_participant_and_a_displaced_session_is_shown_none() {
    let world = World::new();
    let planner = world.participant("planner");
    let old = world.participant("reviewer");
    planner.send("reviewer", "One.");
    old.run(&["read", "c1"]).ok();
    planner.send("c1", "Two.");
    let new = world.pi("after-clear");
    new.run(&["register", "--continue", "reviewer"]).ok();
    for args in [&["read", "c1"][..], &["read", "c1.1"], &["inbox"]] {
        let failed = old.run(args).failed(5);
        assert!(failed.starts_with("displaced: "), "{failed}");
    }
    let failed = old.run_input(&["send", "c1"], "Mine.").failed(5);
    assert!(failed.starts_with("displaced: "), "{failed}");
    assert_eq!(new.send("c1", "Three."), "c1.3");
    assert_eq!(
        untimed(&new.run(&["read", "c1"]).ok()),
        "--- c1.2  Message from planner  TIME\n  Two.\n\n"
    );
    // No command shows which Session sent it.
    let session: String = database(&world)
        .query_row(
            "SELECT session_id FROM messages JOIN sessions ON sessions.id = session
             WHERE number = 3",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(session, "after-clear");
}
