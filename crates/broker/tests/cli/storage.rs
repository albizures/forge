//! What is stored, and what the daemon refuses to touch.
use crate::support::{World, short};
use broker::{Daemon, DaemonConfig, Limits, Word};
use rusqlite::Connection;
use std::{fs, path::PathBuf};

fn database(world: &World) -> PathBuf {
    world.daemon_directory().join("broker.sqlite3")
}

#[test]
fn what_was_acknowledged_survives_a_kill() {
    let mut world = World::without_daemon();
    let daemon = world.daemon_process();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    daemon.kill();
    world.start(Limits::default());
    world.person().run(&["agents", "planner"]).ok();
}

#[test]
fn the_database_uses_a_rollback_journal() {
    let world = World::new();
    world.claude("s1").run(&["register"]).ok();
    // The header's file format numbers: 1 is a rollback journal, 2 a write-ahead log.
    let header = fs::read(database(&world)).unwrap();
    assert_eq!(header[18..20], [1, 1]);
}

#[test]
fn a_database_locked_for_too_long_is_a_storage_error() {
    let world = World::with_limits(short());
    let other = Connection::open(database(&world)).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert_eq!(
        world
            .claude("s1")
            .run(&["register", "--name", "planner"])
            .failed(6),
        "storage error: the daemon could not store this (the database is locked). Nothing was accepted.\n"
    );
    assert_eq!(
        world.person().run(&["agents"]).failed(6),
        "storage error: the daemon could not read its database (the database is locked).\n"
    );
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        world.person().run(&["agents"]).ok(),
        "no Agents are registered\n"
    );
}

#[test]
fn a_database_that_is_not_the_brokers_own_is_refused_untouched() {
    let sql = |sql: &str| {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("made");
        let made = Connection::open(&path).unwrap();
        made.execute_batch(sql).unwrap();
        made.close().unwrap();
        fs::read(path).unwrap()
    };
    let own = {
        let mut world = World::new();
        world.stop();
        fs::read(database(&world)).unwrap()
    };
    let with_schema = |schema: u32| {
        let mut bytes = own.clone();
        bytes[60..64].copy_from_slice(&schema.to_be_bytes());
        bytes
    };
    let databases = [
        ("empty", vec![]),
        ("no database", b"mail".repeat(100)),
        ("foreign", sql("CREATE TABLE records (id)")),
        (
            "foreign with the broker's schema number",
            sql("PRAGMA user_version = 1; CREATE TABLE records (id)"),
        ),
        (
            "foreign with a write-ahead log",
            sql("PRAGMA journal_mode = WAL; CREATE TABLE records (id)"),
        ),
        ("newer", with_schema(2)),
        ("without a schema", with_schema(0)),
    ];
    for (case, bytes) in databases {
        let mut world = World::new();
        world.stop();
        let directory = world.daemon_directory();
        fs::write(database(&world), &bytes).unwrap();
        let refused = Daemon::start(DaemonConfig {
            directory: directory.clone(),
            limits: Limits::default(),
            build: broker::Build::current(),
        })
        .err()
        .unwrap();
        assert_eq!(refused.word, Word::Refused, "{case}: {refused}");
        assert!(refused.message.contains("left untouched"), "{refused}");
        assert_eq!(fs::read(database(&world)).unwrap(), bytes, "{case}");
        let mut left: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["broker.lock", "broker.sqlite3"], "{case}");
    }
}

#[test]
fn an_interrupted_creation_is_done_again() {
    let mut world = World::new();
    world.stop();
    fs::remove_file(database(&world)).unwrap();
    fs::write(world.daemon_directory().join("broker.sqlite3.new"), "half").unwrap();
    world.start(Limits::default());
    world.person().run(&["agents"]).ok();
}
