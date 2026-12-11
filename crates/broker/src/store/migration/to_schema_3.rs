//! The removal release's migration, schema 2 to 3: Spawn leaves the store. Later steps of the
//! same release add their own tests here.
use super::to_schema_2::{BUSY, SCHEMA_2, rows, schema};
use crate::{
    clock,
    name::Name,
    store::{Store, open::SCHEMA},
};
use rusqlite::Connection;
use std::{fs, path::Path};

/// What schema 2 held: planner, with a Session; reviewer, a Child the Operator spawned that is
/// shown; a second planner, a hidden Child reserving the Name to replace the first; a Spawn that
/// failed; and a Conversation of planner and reviewer.
const MAIL: &str = "
    INSERT INTO agents (id, name) VALUES ('a1', 'planner'), ('a2', 'reviewer');
    INSERT INTO agents (id, name, reserved) VALUES ('a3', 'planner', 1);
    INSERT INTO sessions (id, agent_id, vendor, session_id, directory, started_at, last_seen_at,
                          how_began)
        VALUES (1, 'a1', 'claude', 's1', '/work', 10, 20, 'register'),
               (2, 'a2', 'claude', 's2', '/work', 11, 21, 'spawn'),
               (3, 'a3', 'pi', 's3', '/work', 12, 12, 'spawn');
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
    INSERT INTO participants (conversation, agent_id) VALUES (1, 'a1'), (1, 'a2');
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
            "SELECT format('%s %s %s', id, name, retired_at IS NOT NULL) FROM agents ORDER BY id"
        ),
        ["a1 planner 0", "a2 reviewer 0", "a3 planner 1"]
    );
    let retired: i64 = rows(&database, "SELECT retired_at FROM agents WHERE id = 'a3'")[0]
        .parse()
        .unwrap();
    assert!((before..=after).contains(&retired), "{retired}");
    // Its Session no longer acts as it, as after any Retire; begun by Spawn stays history.
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s %s %s %s', id, agent_id, how_began, ifnull(closed_at, '-'),
                           ifnull(how_closed, '-'))
             FROM sessions ORDER BY id"
        ),
        [
            "1 a1 register - -".to_owned(),
            "2 a2 spawn - -".to_owned(),
            format!("3 a3 spawn {retired} retired"),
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
        .execute("INSERT INTO agents (id, name) VALUES ('a4', 'planner')", [])
        .unwrap();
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
