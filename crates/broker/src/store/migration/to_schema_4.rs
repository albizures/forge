//! Schema 3 to 4: Notice Positions, of which an upgraded store has none.
use super::to_schema_2::{BUSY, rows, schema};
use crate::store::{Store, open::Schema};
use rusqlite::Connection;
use std::fs;

/// Schema 3 as the removal release made it, kept as it was.
const SCHEMA_3: Schema = Schema {
    tables: &[
        include_str!("schema-3/participants.sql"),
        include_str!("schema-3/registrations.sql"),
        include_str!("schema-3/messages.sql"),
        include_str!("schema-3/trust.sql"),
    ],
    migrations: &[
        include_str!("to-schema-2.sql"),
        include_str!("to-schema-3.sql"),
    ],
};

/// What schema 3 held: a Message that reviewer sent planner, unread.
const MAIL: &str = "
    INSERT INTO participants (id, name) VALUES ('p1', 'planner'), ('p2', 'reviewer');
    INSERT INTO sessions (id, participant_id, vendor, session_id, directory, started_at,
                          last_seen_at, how_began)
        VALUES (1, 'p1', 'claude', 's1', '/work', 10, 20, 'register'),
               (2, 'p2', 'pi', 's2', '/work', 11, 21, 'register');
    INSERT INTO conversations (number) VALUES (1);
    INSERT INTO conversation_participants (conversation, participant_id, read_position)
        VALUES (1, 'p1', 0), (1, 'p2', 0);
    INSERT INTO messages (id, conversation, number, sender, kind, session, body, sent_at,
                          sender_unread)
        VALUES ('m1', 1, 1, 'p2', 'message', 2, 'Hello.', 30, 0);
    INSERT INTO recipients (message, conversation, participant_id, had_session)
        VALUES ('m1', 1, 'p1', 1);
";

/// A directory with a database of schema 3 that holds [`MAIL`].
fn schema_3() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    drop(Store::open_as(directory.path(), BUSY, &SCHEMA_3).unwrap());
    Connection::open(directory.path().join("broker.sqlite3"))
        .unwrap()
        .execute_batch(MAIL)
        .unwrap();
    directory
}

#[test]
fn mail_survives_and_no_session_was_told_of_any() {
    let directory = schema_3();
    let database = directory.path().join("broker.sqlite3");

    drop(Store::open(directory.path(), BUSY).unwrap());

    assert_eq!(
        rows(&database, "SELECT user_version FROM pragma_user_version"),
        ["4"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s', messages.id, name, body)
             FROM messages JOIN participants ON participants.id = sender"
        ),
        ["m1 reviewer Hello."]
    );
    assert_eq!(
        rows(&database, "SELECT count(*) FROM notice_positions"),
        ["0"]
    );
    let backups: Vec<_> = fs::read_dir(directory.path().join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let [backup] = &backups[..] else {
        panic!("{backups:?}")
    };
    assert!(backup.starts_with("schema-3-"), "{backup}");
}

#[test]
fn a_migrated_database_is_what_a_new_one_is() {
    let migrated = schema_3();
    drop(Store::open(migrated.path(), BUSY).unwrap());
    let new = tempfile::tempdir().unwrap();
    drop(Store::open(new.path(), BUSY).unwrap());

    let [migrated, new] =
        [migrated.path(), new.path()].map(|directory| schema(&directory.join("broker.sqlite3")));
    assert_eq!(migrated, new);
}
