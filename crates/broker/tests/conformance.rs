//! The broker follows Tool Contract 1, as the contract crate's helper checks it.
#![cfg(unix)]

use forge_broker::{Build, Daemon, DaemonConfig, Limits};
use forge_identity::SecretKey;
use forge_tool_contract::conformance::{Conformance, Scenarios, Store};
use rusqlite::Connection;
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::Path,
    process::Command,
};

/// Schema 1, as the broker's first release made it.
const SCHEMA_1: [&str; 4] = [
    include_str!("../src/store/migration/schema-1/agents.sql"),
    include_str!("../src/store/migration/schema-1/registrations.sql"),
    include_str!("../src/store/migration/schema-1/messages.sql"),
    include_str!("../src/store/migration/schema-1/spawns.sql"),
];

/// The broker's store states, made from a database a daemon of this build created: the `current`
/// one, which a newer store's backup holds.
struct BrokerStore {
    current: Vec<u8>,
}

impl BrokerStore {
    /// A database of this build's schema, as a stopped daemon left it.
    fn current() -> Vec<u8> {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("broker");
        Daemon::start(DaemonConfig {
            directory: directory.clone(),
            limits: Limits::default(),
            build: Build::current(),
        })
        .unwrap()
        .stop();
        fs::read(directory.join("broker.sqlite3")).unwrap()
    }

    /// A valid broker database whose schema is above this build's.
    fn write_newer(&self, dir: &Path) {
        let path = dir.join("broker.sqlite3");
        fs::write(&path, &self.current).unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .pragma_update(None, "user_version", Build::current().schema + 1)
            .unwrap();
        connection.close().unwrap();
    }
}

impl Scenarios for BrokerStore {
    fn newer_store(&self, dir: &Path) {
        self.write_newer(dir);
    }

    fn newer_store_with_backup(&self, dir: &Path) {
        self.write_newer(dir);
        let backups = dir.join("backups");
        DirBuilder::new().mode(0o700).create(&backups).unwrap();
        fs::write(
            backups.join(format!(
                "schema-{}-20260101T000000.000Z.sqlite3",
                Build::current().schema
            )),
            &self.current,
        )
        .unwrap();
    }

    /// A database of schema 1 that already has a table the step to schema 2 makes.
    fn failing_migration(&self, dir: &Path) -> bool {
        let connection = Connection::open(dir.join("broker.sqlite3")).unwrap();
        for tables in SCHEMA_1 {
            connection.execute_batch(tables).unwrap();
        }
        connection
            .execute_batch("CREATE TABLE issuers (key TEXT) STRICT")
            .unwrap();
        connection
            .pragma_update(None, "application_id", 0x4252_4b52)
            .unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection.close().unwrap();
        true
    }
}

/// A store of this build's schema that trusts one Issuer, made by a daemon with the Restricted
/// Socket off and the Operator's `trust add`.
fn trusting_store() -> Vec<u8> {
    let scratch = tempfile::tempdir().unwrap();
    let directory = scratch.path().join("broker");
    let daemon = Daemon::start(DaemonConfig {
        directory: directory.clone(),
        limits: Limits::default(),
        build: Build::current(),
    })
    .unwrap();
    let key = SecretKey::generate().unwrap().public_key().to_string();
    let added = Command::new(env!("CARGO_BIN_EXE_forge-broker"))
        .args(["trust", "add", &key, "--operator"])
        .env_clear()
        .env("FORGE_BROKER_DIR", &directory)
        .output()
        .unwrap();
    assert!(added.status.success(), "{added:?}");
    daemon.stop();
    fs::read(directory.join("broker.sqlite3")).unwrap()
}

#[test]
fn the_broker_follows_the_tool_contract_with_the_restricted_socket_on() {
    // The helper gives each daemon an empty directory, so a stand-in puts in what turning the
    // socket on needs, a trusted Issuer and the config, unless a scenario put a store there.
    let scratch = tempfile::tempdir().unwrap();
    let store = BrokerStore {
        current: trusting_store(),
    };
    let template = scratch.path().join("trusting.sqlite3");
    fs::write(&template, &store.current).unwrap();
    let bin = scratch.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let wrapper = bin.join("forge-broker");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = daemon ] && [ \"$2\" = run ] && [ \"$3\" = --dir ]; then\n\
             \tmkdir -p -m 700 \"$4\"\n\
             \t[ -e \"$4/broker.sqlite3\" ] || cp '{}' \"$4/broker.sqlite3\"\n\
             \tprintf '[restricted]\\nenabled = true\\n' > \"$4/config.toml\"\n\
             fi\n\
             exec '{}' \"$@\"\n",
            template.display(),
            env!("CARGO_BIN_EXE_forge-broker"),
        ),
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    Conformance::new(&wrapper, Store::With(&store))
        .run()
        .expect("forge-broker follows the Tool Contract with the Restricted Socket on");
}

#[test]
fn the_broker_follows_the_tool_contract() {
    let store = BrokerStore {
        current: BrokerStore::current(),
    };
    Conformance::new(env!("CARGO_BIN_EXE_forge-broker"), Store::With(&store))
        .run()
        .expect("forge-broker follows the Tool Contract");
}
