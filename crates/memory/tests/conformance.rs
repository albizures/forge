//! forge-memory follows Tool Contract 1, as the contract crate's helper checks it.
#![cfg(unix)]

use forge_memory::{Build, Clock, Daemon, DaemonConfig, Limits};
use forge_tool_contract::conformance::{Conformance, Scenarios, Store};
use rusqlite::Connection;
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::DirBuilderExt,
    path::Path,
};

/// The store states of forge-memory, made from a database a daemon of this build created.
struct MemoryStore;

impl MemoryStore {
    /// A database of this build's schema, as a stopped daemon left it.
    fn current() -> Vec<u8> {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("memory");
        Daemon::start(DaemonConfig {
            directory: directory.clone(),
            limits: Limits::default(),
            build: Build::current(),
            clock: Clock::default(),
        })
        .unwrap()
        .stop();
        fs::read(directory.join("memory.sqlite3")).unwrap()
    }

    /// A valid memory database whose schema is above this build's.
    fn write_newer(dir: &Path) {
        let path = dir.join("memory.sqlite3");
        fs::write(&path, Self::current()).unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .pragma_update(None, "user_version", Build::current().schema + 1)
            .unwrap();
        connection.close().unwrap();
    }
}

impl Scenarios for MemoryStore {
    fn newer_store(&self, dir: &Path) {
        Self::write_newer(dir);
    }

    fn newer_store_with_backup(&self, dir: &Path) {
        Self::write_newer(dir);
        let backups = dir.join("backups");
        DirBuilder::new().mode(0o700).create(&backups).unwrap();
        fs::write(
            backups.join(format!(
                "schema-{}-20260101T000000.000Z.sqlite3",
                Build::current().schema
            )),
            Self::current(),
        )
        .unwrap();
    }

    // `failing_migration` keeps the default, which skips its check: schema 1 is the only schema
    // and has no migration steps, so no store's migration can fail yet. The first migration step
    // adds this scenario; until then the store's own migration tests cover exit 8.
}

#[test]
fn forge_memory_follows_the_tool_contract() {
    Conformance::new(
        env!("CARGO_BIN_EXE_forge-memory"),
        Store::With(&MemoryStore),
    )
    .run()
    .expect("forge-memory follows the Tool Contract");
}
