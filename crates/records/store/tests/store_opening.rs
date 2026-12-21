//! Opening a store: a fresh one is a records database at the current schema, and every other kind of file
//! is refused, untouched, with its own error code.
use forge_records_app::{NewRecord, RecordRepository, RecordType};
use forge_records_store::{SCHEMA, SqliteStore, needs_operator};
use rusqlite::Connection;
use std::{fs, path::PathBuf};

/// `RCDS`, records' own application id.
const RECORDS: i64 = 0x5243_4453;
/// `FORG`, the old forge's application id.
const OLD_FORGE: i64 = 0x464f_5247;

struct Directory(tempfile::TempDir);

impl Directory {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn database(&self) -> PathBuf {
        self.0.path().join("records.sqlite3")
    }

    /// A records store, made by opening it.
    fn with_store() -> Self {
        let directory = Self::new();
        drop(SqliteStore::open(&directory.database()).unwrap());
        directory
    }

    fn pragma(&self, name: &str) -> i64 {
        Connection::open(self.database())
            .unwrap()
            .pragma_query_value(None, name, |row| row.get(0))
            .unwrap()
    }

    fn set(&self, sql: &str) {
        Connection::open(self.database())
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    /// Opens it, expecting a refusal with this code that changes nothing on disk.
    fn refused(&self, code: &str) -> String {
        let before = self.listing();
        let error = SqliteStore::open(&self.database())
            .err()
            .unwrap_or_else(|| panic!("expected {code}"));
        assert_eq!(error.code, code, "{}", error.message);
        assert!(needs_operator(&error), "{code}");
        assert!(
            error.message.contains("records.sqlite3"),
            "{}",
            error.message
        );
        assert_eq!(self.listing(), before);
        error.message
    }

    /// Every file in the directory, with its bytes.
    fn listing(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut folders = vec![self.0.path().to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    files.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        files.sort();
        files
    }
}

#[test]
fn a_fresh_store_is_a_records_database_at_the_current_schema() {
    let directory = Directory::with_store();
    assert_eq!(directory.pragma("application_id"), RECORDS);
    assert_eq!(directory.pragma("user_version"), i64::from(SCHEMA));
    // Nothing else is left beside it.
    let names: Vec<_> = directory
        .listing()
        .into_iter()
        .map(|(path, _)| path.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["records.sqlite3"]);
}

// Changed by "How do existing Records and skills move to default@1?" (issue 09): a new database
// gets `default@1`, the one Scheme Version every Board has, and nothing else.
#[test]
fn opening_a_fresh_store_seeds_only_default_1() {
    let directory = Directory::with_store();
    let connection = Connection::open(directory.database()).unwrap();
    let tables: Vec<String> = connection
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(!tables.is_empty());
    for table in tables {
        let rows: i64 = connection
            .query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |row| {
                row.get(0)
            })
            .unwrap();
        let seeded = i64::from(table == "scheme_versions");
        assert_eq!(rows, seeded, "{table}");
    }
}

#[test]
fn a_reopened_store_keeps_its_record_history() {
    let directory = Directory::new();
    let store = SqliteStore::open(&directory.database()).unwrap();
    let record = store
        .open_record(&NewRecord {
            // Changed by ADR-0018: a Record Type is a validated name, no longer an enum.
            record_type: RecordType::new("task").unwrap(),
            body: "Durable record history".into(),
            // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): one
            // open for every type, with an optional scope and an optional parent.
            project_scope: Some(vec![]),
            parent: None,
        })
        .unwrap();
    drop(store);

    let reopened = SqliteStore::open(&directory.database()).unwrap();
    assert_eq!(reopened.show_record(record.id).unwrap(), record);
    assert_eq!(reopened.list_record_updates(record.id).unwrap().len(), 1);
}

#[test]
fn a_file_that_is_no_database_is_refused() {
    let directory = Directory::new();
    for contents in [&b""[..], b"short", &[b'x'; 4096]] {
        fs::write(directory.database(), contents).unwrap();
        let message = directory.refused("store-not-a-database");
        assert!(message.contains("is not a database"), "{message}");
    }
}

#[test]
fn a_database_of_another_kind_is_refused() {
    let directory = Directory::new();
    directory.set("CREATE TABLE records (id INTEGER PRIMARY KEY, body TEXT NOT NULL);");
    let message = directory.refused("store-not-records");
    assert!(message.contains("is not a records database"), "{message}");
}

#[test]
fn an_old_forge_store_at_schema_20_or_21_is_refused_as_not_a_records_database() {
    for (application_id, schema) in [(0, 20), (OLD_FORGE, 20), (OLD_FORGE, 21)] {
        let directory = Directory::new();
        directory.set(&format!(
            "CREATE TABLE workspaces (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, root TEXT UNIQUE NOT NULL);
             INSERT INTO workspaces VALUES ('old', 'Old', '/');
             CREATE TABLE records (id INTEGER PRIMARY KEY NOT NULL, body TEXT NOT NULL);
             INSERT INTO records VALUES (1, 'Retain this history');
             PRAGMA application_id = {application_id};
             PRAGMA user_version = {schema};"
        ));
        let message = directory.refused("store-not-records");
        assert!(message.contains("is not a records database"), "{message}");
    }
}

#[test]
fn a_store_with_a_write_ahead_log_is_refused() {
    let directory = Directory::with_store();
    directory.set("PRAGMA journal_mode = WAL;");
    let message = directory.refused("store-write-ahead-log");
    assert!(message.contains("write-ahead log"), "{message}");
}

#[test]
fn a_store_of_an_unknown_or_newer_schema_is_refused() {
    for schema in [0, SCHEMA + 1, 21, 2_000_000_000] {
        let directory = Directory::with_store();
        directory.set(&format!("PRAGMA user_version = {schema};"));
        let message = directory.refused("store-unknown-schema");
        assert!(
            message.contains(&format!(
                "has schema {schema}, and this forge-records uses schema {SCHEMA}"
            )),
            "{message}"
        );
    }
}

#[test]
fn a_damaged_store_is_refused() {
    let directory = Directory::with_store();
    let mut bytes = fs::read(directory.database()).unwrap();
    assert!(bytes.len() > 8192, "{}", bytes.len());
    bytes[4096..4196].fill(0xff);
    fs::write(directory.database(), &bytes).unwrap();
    let message = directory.refused("store-damaged");
    assert!(message.contains("is damaged"), "{message}");
}

#[test]
fn a_missing_store_is_refused_while_its_journal_remains() {
    let directory = Directory::new();
    fs::write(directory.0.path().join("records.sqlite3-journal"), "half").unwrap();
    let message = directory.refused("store-missing");
    assert!(message.contains("journal"), "{message}");
}

#[test]
fn a_missing_store_is_refused_while_backups_remain() {
    let directory = Directory::new();
    let backups = directory.0.path().join("backups");
    fs::create_dir(&backups).unwrap();
    fs::write(
        backups.join("schema-1-20261207T000000.000Z.sqlite3"),
        "copy",
    )
    .unwrap();
    let message = directory.refused("store-missing");
    assert!(message.contains("backups exist"), "{message}");
}

#[test]
fn an_empty_backups_folder_does_not_stop_a_fresh_store() {
    let directory = Directory::new();
    fs::create_dir(directory.0.path().join("backups")).unwrap();
    drop(SqliteStore::open(&directory.database()).unwrap());
    assert_eq!(directory.pragma("user_version"), i64::from(SCHEMA));
}

#[test]
fn ordinary_storage_failures_do_not_need_the_operator() {
    let directory = Directory::new();
    let error = SqliteStore::open(&directory.0.path().join("missing/records.sqlite3"))
        .err()
        .unwrap();
    assert_eq!(error.code, "storage", "{}", error.message);
    assert!(!needs_operator(&error));
}
