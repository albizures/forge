//! The broker's own first migration, schema 1 to 2: trusted Issuers, Blocked Principals and an
//! Agent's Principal, with Sessions and registrations of the `token` kind.
use crate::store::{Store, open::Schema};
use rusqlite::Connection;
use std::{fs, path::Path, time::Duration};

/// Schema 1 as release 0 made it, kept as it was.
const SCHEMA_1: Schema = Schema {
    tables: &[
        include_str!("schema-1/agents.sql"),
        include_str!("schema-1/registrations.sql"),
        include_str!("schema-1/messages.sql"),
        include_str!("schema-1/spawns.sql"),
    ],
    migrations: &[],
};

/// Schema 2 as release 1 made it, kept as it was, and the way to it.
pub(super) const SCHEMA_2: Schema = Schema {
    tables: &[
        include_str!("schema-2/agents.sql"),
        include_str!("schema-2/registrations.sql"),
        include_str!("schema-2/messages.sql"),
        include_str!("schema-2/spawns.sql"),
        include_str!("schema-2/trust.sql"),
    ],
    migrations: &[include_str!("to-schema-2.sql")],
};

pub(super) const BUSY: Duration = Duration::from_millis(100);

/// What schema 1 held: Agents with Sessions, a registration, a Conversation
/// and a Retired Agent.
const MAIL: &str = "
    INSERT INTO agents (id, name) VALUES ('a1', 'planner'), ('a2', 'reviewer');
    INSERT INTO agents (id, name, retired_at) VALUES ('a0', 'planner', 5);
    INSERT INTO sessions (id, agent_id, vendor, session_id, directory, started_at, last_seen_at,
                          how_began)
        VALUES (1, 'a1', 'claude', 's1', '/work', 10, 20, 'register'),
               (2, 'a2', 'pi', 's2', '/work', 11, 21, 'register');
    INSERT INTO registrations (id, vendor, session_id, directory, wanted, name, change)
        VALUES ('r1', 'claude', 's1', '/work', 'new', 'planner', 'new');
    INSERT INTO conversations (number) VALUES (1);
    INSERT INTO participants (conversation, agent_id) VALUES (1, 'a1'), (1, 'a2');
";

pub(super) fn rows(path: &Path, sql: &str) -> Vec<String> {
    let connection = Connection::open(path).unwrap();
    let mut statement = connection.prepare(sql).unwrap();
    statement
        .query_map([], |row| {
            Ok(match row.get_ref(0)? {
                rusqlite::types::ValueRef::Integer(number) => number.to_string(),
                value => value.as_str()?.to_owned(),
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// A directory with a database of schema 1 that holds [`MAIL`].
fn schema_1() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    drop(Store::open_as(directory.path(), BUSY, &SCHEMA_1).unwrap());
    Connection::open(directory.path().join("broker.sqlite3"))
        .unwrap()
        .execute_batch(MAIL)
        .unwrap();
    directory
}

#[test]
fn agents_and_sessions_survive_and_the_new_tables_are_empty() {
    let directory = schema_1();
    let database = directory.path().join("broker.sqlite3");

    drop(Store::open_as(directory.path(), BUSY, &SCHEMA_2).unwrap());

    assert_eq!(
        rows(&database, "SELECT user_version FROM pragma_user_version"),
        ["2"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s %s', id, name, ifnull(retired_at, '-'),
                           ifnull(principal, '-'))
             FROM agents ORDER BY id"
        ),
        ["a0 planner 5 -", "a1 planner - -", "a2 reviewer - -"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s %s %s %s %d %d %s', id, agent_id, vendor, session_id, directory,
                           started_at, last_seen_at, how_began)
             FROM sessions ORDER BY id"
        ),
        [
            "1 a1 claude s1 /work 10 20 register",
            "2 a2 pi s2 /work 11 21 register"
        ]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%s %s %s %s', id, vendor, session_id, name) FROM registrations"
        ),
        ["r1 claude s1 planner"]
    );
    assert_eq!(
        rows(
            &database,
            "SELECT format('%d %s', conversation, agent_id) FROM participants ORDER BY agent_id"
        ),
        ["1 a1", "1 a2"]
    );
    for table in ["issuers", "blocked_principals"] {
        assert_eq!(
            rows(&database, &format!("SELECT count(*) FROM {table}")),
            ["0"]
        );
    }
    let backups: Vec<_> = fs::read_dir(directory.path().join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let [backup] = &backups[..] else {
        panic!("{backups:?}")
    };
    assert!(backup.starts_with("schema-1-"), "{backup}");
}

/// Every table, index and trigger, with comments, spacing and quotes that do not change what it
/// is left out.
pub(super) fn schema(path: &Path) -> Vec<String> {
    let mut schema = rows(
        path,
        "SELECT format('%s %s %s', type, name, ifnull(sql, '')) FROM sqlite_schema ORDER BY name",
    );
    for sql in &mut schema {
        let words: Vec<&str> = sql
            .lines()
            .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
            .flat_map(str::split_whitespace)
            .collect();
        *sql = words.join(" ").replace('"', "");
    }
    schema
}

#[test]
fn a_migrated_database_is_what_a_new_one_is() {
    let migrated = schema_1();
    drop(Store::open_as(migrated.path(), BUSY, &SCHEMA_2).unwrap());
    let new = tempfile::tempdir().unwrap();
    drop(Store::open_as(new.path(), BUSY, &SCHEMA_2).unwrap());

    let [migrated, new] =
        [migrated.path(), new.path()].map(|directory| schema(&directory.join("broker.sqlite3")));
    assert_eq!(migrated, new);
    assert!(
        new.iter()
            .any(|sql| sql.contains("'claude', 'pi', 'token'")),
        "{new:#?}"
    );
}
