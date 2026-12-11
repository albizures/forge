//! The removal release's migration, schema 2 to 3: Spawn and herdr leave the store, and Agents are
//! renamed Participants.
use super::to_schema_2::{BUSY, SCHEMA_2, rows, schema};
use crate::{
    clock,
    name::Name,
    store::{Store, open::SCHEMA},
};
use rusqlite::Connection;
use std::{fs, path::Path};

/// What schema 2 held: planner, with a Session that herdr showed in a pane; reviewer, a Child the
/// Operator spawned that herdr showed and then found to have Ended; a second planner, a hidden
/// Child reserving the Name to replace the first; a Spawn that failed; a Conversation of planner
/// and reviewer; and a registration that took planner over while herdr showed its Session.
const MAIL: &str = "
    INSERT INTO agents (id, name) VALUES ('a1', 'planner'), ('a2', 'reviewer');
    INSERT INTO agents (id, name, reserved) VALUES ('a3', 'planner', 1);
    INSERT INTO sessions (id, agent_id, vendor, session_id, directory, started_at, last_seen_at,
                          how_began)
        VALUES (3, 'a3', 'pi', 's3', '/work', 12, 12, 'spawn');
    INSERT INTO sessions (id, agent_id, vendor, session_id, directory, started_at, last_seen_at,
                          how_began, herdr_socket, sighted_at, pane, herdr_state, absent_since,
                          stopped_at, closed_at, how_closed)
        VALUES (1, 'a1', 'claude', 's1', '/work', 10, 20, 'register', '/herdr.sock', 20,
                'w1:p1', 'idle', NULL, NULL, NULL, NULL),
               (2, 'a2', 'claude', 's2', '/work', 11, 21, 'spawn', '/herdr.sock', 21, NULL, NULL,
                22, 23, NULL, NULL),
               (4, 'a1', 'claude', 's0', '/work', 5, 9, 'register', '/herdr.sock', 9, 'w1:p0',
                'working', NULL, NULL, 10, 'displaced');
    INSERT INTO registrations (id, vendor, session_id, directory, wanted, wanted_name, name,
                               change, previous, previous_running)
        VALUES ('r1', 'claude', 's1', '/work', 'continue', 'planner', 'planner', 'continued', 4,
                'shown');
    INSERT INTO spawns (id, asked, child, session, replaces, vendor, directory, arguments, account,
                        herdr_socket, workspace, instructions, began_at, shown_at, result,
                        result_at)
        VALUES ('p2', 'digest', 'a2', 2, NULL, 'claude', '/work', '[]', '/home/.claude',
                '/herdr.sock', 'w1', 'Look.', 11, 11, 'started', 11),
               ('p3', 'digest', 'a3', 3, 'a1', 'pi', '/work', '[]', '/home/.pi',
                '/herdr.sock', 'w1', 'Fix.', 12, NULL, NULL, NULL);
    INSERT INTO failed_spawns (id, asked, name, replaces, vendor, directory, herdr_socket,
                               workspace, failed_at, because)
        VALUES ('p4', 'digest', 'painter', 0, 'claude', '/work', '/herdr.sock', 'w1', 13, 'no');
    INSERT INTO conversations (number) VALUES (1);
    INSERT INTO participants (conversation, agent_id, read_position) VALUES (1, 'a1', 1), (1, 'a2', 0);
    INSERT INTO messages (id, conversation, number, sender, kind, session, body, sent_at,
                          sender_unread)
        VALUES ('m1', 1, 1, 'a1', 'message', 1, 'Hello.', 30, 0);
    INSERT INTO recipients (message, conversation, agent_id, had_session)
        VALUES ('m1', 1, 'a2', 1);
";

/// A directory with a database of schema 2 that holds [`MAIL`].
fn schema_2() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    drop(Store::open_as(directory.path(), BUSY, &SCHEMA_2).unwrap());
    Connection::open(directory.path().join("broker.sqlite3"))
        .unwrap()
        .execute_batch(MAIL)
        .unwrap();
    directory
}

fn backups(directory: &Path) -> Vec<String> {
    fs::read_dir(directory.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn reserved_agents_are_retired_and_spawns_are_forgotten() {
    let directory = schema_2();
    let database = directory.path().join("broker.sqlite3");

    let before = clock::now().unwrap();
    let store = Store::open(directory.path(), BUSY).unwrap();
    let after = clock::now().unwrap();

    assert_eq!(
        rows(&database, "SELECT user_version FROM pragma_user_version"),
        [SCHEMA.to_string()]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s', id, name, retired_at IS NOT NULL) FROM participants
             ORDER BY id"
        ),
        ["a1 planner 0", "a2 reviewer 0", "a3 planner 1"]
    );
    let retired: i64 = rows(
        &database,
        "SELECT retired_at FROM participants WHERE id = 'a3'",
    )[0]
    .parse()
    .unwrap();
    assert!((before..=after).contains(&retired), "{retired}");
    // Its Session no longer acts as it, as after any Retire; begun by Spawn stays history.
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s %s %s %s', id, participant_id, how_began, ifnull(closed_at, '-'),
                           ifnull(how_closed, '-'))
             FROM sessions ORDER BY id"
        ),
        [
            "1 a1 register - -".to_owned(),
            "2 a2 spawn - -".to_owned(),
            format!("3 a3 spawn {retired} retired"),
            "4 a1 register 10 displaced".to_owned(),
        ]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s', id, sender, body) FROM messages"
        ),
        ["m1 a1 Hello."]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT name FROM sqlite_schema
             WHERE name IN ('spawns', 'failed_spawns', 'started_is_final')
                 OR sql LIKE '%reserved%'"
        ),
        Vec::<String>::new()
    );
    let backups = backups(directory.path());
    let [backup] = &backups[..] else {
        panic!("{backups:?}")
    };
    assert!(backup.starts_with("schema-2-"), "{backup}");

    // Nobody is about to take planner any more, so the Operator can Retire it, and the Name is free.
    let planner = Name::parse("planner").unwrap();
    store.retire(&planner, after).unwrap();
    drop(store);
    Connection::open(&database)
        .unwrap()
        .execute(
            "INSERT INTO participants (id, name) VALUES ('a4', 'planner')",
            [],
        )
        .unwrap();
}

#[test]
fn herdr_and_what_it_showed_are_forgotten() {
    let directory = schema_2();
    let database = directory.path().join("broker.sqlite3");
    drop(Store::open(directory.path(), BUSY).unwrap());

    let columns = |table: &str| {
        rows(
            &database,
            &format!("SELECT name FROM pragma_table_info('{table}') ORDER BY cid"),
        )
    };
    assert_eq!(
        columns("sessions"),
        [
            "id",
            "participant_id",
            "vendor",
            "session_id",
            "directory",
            "started_at",
            "last_seen_at",
            "closed_at",
            "how_began",
            "how_closed"
        ]
    );
    assert!(
        !columns("registrations").contains(&"previous_running".to_owned()),
        "{:?}",
        columns("registrations")
    );
    // Every Session keeps what broker itself knew of it.
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s %s %s %d %d', id, participant_id, vendor, session_id, started_at,
                           last_seen_at)
             FROM sessions ORDER BY id"
        ),
        [
            "1 a1 claude s1 10 20",
            "2 a2 claude s2 11 21",
            "3 a3 pi s3 12 12",
            "4 a1 claude s0 5 9"
        ]
    );
    // A registration that comes again is told what it was told, without what herdr showed.
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s %d', id, name, change, previous) FROM registrations"
        ),
        ["r1 planner continued 4"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT name FROM sqlite_schema
             WHERE sql LIKE '%herdr%' OR sql LIKE '%sighted%' OR sql LIKE '%absent%'"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn agents_are_renamed_participants_and_keep_every_row_and_reference() {
    let directory = schema_2();
    let database = directory.path().join("broker.sqlite3");
    drop(Store::open(directory.path(), BUSY).unwrap());

    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s', id, name) FROM participants ORDER BY id"
        ),
        ["a1 planner", "a2 reviewer", "a3 planner"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s', sessions.id, name)
             FROM sessions JOIN participants ON participants.id = participant_id
             ORDER BY sessions.id"
        ),
        ["1 planner", "2 reviewer", "3 planner", "4 planner"]
    );
    // A Conversation's Participants, its Message's sender and Recipient, and their Read Positions.
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s %d', conversation, name, read_position)
             FROM conversation_participants JOIN participants ON participants.id = participant_id
             ORDER BY name"
        ),
        ["1 planner 1", "1 reviewer 0"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s', messages.id, sender.name, recipient.name)
             FROM messages
             JOIN participants AS sender ON sender.id = messages.sender
             JOIN recipients ON recipients.message = messages.id
             JOIN participants AS recipient ON recipient.id = recipients.participant_id"
        ),
        ["m1 planner reviewer"]
    );
    assert_eq!(
        rows(&database, "SELECT * FROM pragma_foreign_key_check"),
        Vec::<String>::new()
    );
    // No name in the store says agent any more; comments that a rename kept may.
    assert_eq!(
        rows(
            &database,
            "SELECT name FROM sqlite_schema WHERE name GLOB '*agent*' OR sql GLOB '*agent*'"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn a_migrated_database_is_what_a_new_one_is() {
    let migrated = schema_2();
    drop(Store::open(migrated.path(), BUSY).unwrap());
    let new = tempfile::tempdir().unwrap();
    drop(Store::open(new.path(), BUSY).unwrap());

    let [migrated, new] =
        [migrated.path(), new.path()].map(|directory| schema(&directory.join("broker.sqlite3")));
    assert_eq!(migrated, new);
}
