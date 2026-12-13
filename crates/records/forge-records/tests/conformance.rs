//! forge-records follows Tool Contract 1, as the contract crate's helper checks it.
#![cfg(unix)]

use forge_records_cli::Build;
use forge_records_server::{Daemon, DaemonConfig, SCHEMA};
use forge_tool_contract::conformance::{Conformance, Scenarios, Store};
use rusqlite::Connection;
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::DirBuilderExt,
    path::Path,
};

/// Schema 1 as its release made it, frozen.
const SCHEMA_1: [&str; 5] = [
    include_str!("../../store/src/database/migration/schema-1/workspaces.sql"),
    include_str!("../../store/src/database/migration/schema-1/projects.sql"),
    include_str!("../../store/src/database/migration/schema-1/records.sql"),
    include_str!("../../store/src/database/migration/schema-1/notes.sql"),
    include_str!("../../store/src/database/migration/schema-1/forced_completions.sql"),
];

/// The store states of forge-records, made from a store a daemon of this build created.
struct RecordsStore;

impl RecordsStore {
    /// A store of this build's schema, as a stopped daemon left it.
    fn current() -> Vec<u8> {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("records");
        Daemon::start(DaemonConfig {
            directory: directory.clone(),
            build: Build {
                version: "0.1.0".into(),
                commit: "conformance".into(),
                dirty: false,
                protocol: forge_records_cli::PROTOCOL,
                schema: SCHEMA,
            },
        })
        .unwrap()
        .stop();
        fs::read(directory.join("records.sqlite3")).unwrap()
    }

    /// A valid records store whose schema is above this build's.
    fn write_newer(dir: &Path) {
        let path = dir.join("records.sqlite3");
        fs::write(&path, Self::current()).unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .pragma_update(None, "user_version", SCHEMA + 1)
            .unwrap();
        connection.close().unwrap();
    }
}

impl Scenarios for RecordsStore {
    fn newer_store(&self, dir: &Path) {
        Self::write_newer(dir);
    }

    fn newer_store_with_backup(&self, dir: &Path) {
        Self::write_newer(dir);
        let backups = dir.join("backups");
        DirBuilder::new().mode(0o700).create(&backups).unwrap();
        fs::write(
            backups.join(format!("schema-{SCHEMA}-20260101T000000.000Z.sqlite3")),
            Self::current(),
        )
        .unwrap();
    }

    /// A database of schema 1 with one Slug in two Workspaces, which schema 2 cannot hold.
    fn failing_migration(&self, dir: &Path) -> bool {
        let connection = Connection::open(dir.join("records.sqlite3")).unwrap();
        for tables in SCHEMA_1 {
            connection.execute_batch(tables).unwrap();
        }
        connection
            .execute_batch(
                "INSERT INTO workspaces VALUES ('factory'), ('personal');
                 INSERT INTO projects VALUES ('factory', 'forge', NULL), ('personal', 'forge', NULL);
                 PRAGMA application_id = 0x52434453;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        connection.close().unwrap();
        true
    }
}

#[test]
fn forge_records_follows_the_tool_contract() {
    Conformance::new(
        env!("CARGO_BIN_EXE_forge-records"),
        Store::With(&RecordsStore),
    )
    .run()
    .expect("forge-records follows the Tool Contract");
}
