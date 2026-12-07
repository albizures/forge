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

    // `failing_migration` keeps the default, which skips its check: schema 1 is the only schema
    // and has no migration steps, so no store's migration can fail yet. The first migration step
    // adds this scenario; until then the store's own migration tests and the binary's exit-code
    // test cover exit 8 for a failed migration.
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
