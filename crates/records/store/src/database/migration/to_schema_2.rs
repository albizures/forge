//! forge-records' own first migration, schema 1 to 2: one board, with Projects named by their id.
use crate::database::{
    MIGRATION_FAILED,
    open::{CURRENT, Schema, open_as},
};
use rusqlite::Connection;
use std::{path::Path, time::Duration};

/// Schema 1 as release 0.1.0 made it, kept as it was.
const SCHEMA_1: Schema = Schema {
    tables: &[
        include_str!("schema-1/workspaces.sql"),
        include_str!("schema-1/projects.sql"),
        include_str!("schema-1/records.sql"),
        include_str!("schema-1/notes.sql"),
        include_str!("schema-1/forced_completions.sql"),
    ],
    migrations: &[],
};

const BUSY: Duration = Duration::from_millis(100);

/// Every table, index and trigger, without the comments, spacing and quotes that do not change
/// what it is.
fn schema(connection: &Connection) -> Vec<String> {
    connection
        .prepare("SELECT type, name, ifnull(sql, '') FROM sqlite_schema ORDER BY type, name")
        .unwrap()
        .query_map([], |row| {
            let sql: String = row.get(2)?;
            let words: Vec<&str> = sql
                .lines()
                .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
                .flat_map(str::split_whitespace)
                .collect();
            Ok(format!(
                "{} {} {}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                words.join(" ").replace('"', "")
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn open(path: &Path, as_schema: &Schema) -> Connection {
    open_as(path, BUSY, as_schema).unwrap()
}

#[test]
fn a_migrated_database_has_the_schema_of_a_new_one() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let old = first.path().join("records.sqlite3");
    let new = second.path().join("records.sqlite3");
    drop(open(&old, &SCHEMA_1));
    let migrated = schema(&open(&old, &CURRENT));
    assert_eq!(migrated, schema(&open(&new, &CURRENT)));
    assert!(migrated.len() > 10, "{migrated:#?}");
    assert!(
        !migrated
            .iter()
            .any(|entry| entry.to_lowercase().contains("workspace")),
        "{migrated:#?}"
    );
}

#[test]
fn one_slug_in_two_workspaces_is_never_merged() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    open(&path, &SCHEMA_1)
        .execute_batch(
            "INSERT INTO workspaces VALUES ('one'), ('two');
             INSERT INTO projects VALUES ('one', 'api', 'same'), ('two', 'api', 'same');",
        )
        .unwrap();
    let refused = open_as(&path, BUSY, &CURRENT).expect_err("a refused migration");
    assert_eq!(refused.code, MIGRATION_FAILED, "{}", refused.message);
    drop(open(&path, &SCHEMA_1));
}
