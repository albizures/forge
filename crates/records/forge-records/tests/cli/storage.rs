//! What the daemon refuses to touch, and how `daemon run` ends then: exit 8 for a store that needs
//! the Operator, an ordinary nonzero exit for everything else.
use crate::support::{World, arg, build};
use rusqlite::Connection;
use std::{
    fs::{self, File},
    ops::Range,
    path::{Path, PathBuf},
};

fn database(world: &World) -> PathBuf {
    world.database()
}

/// Runs the built binary's `daemon run`, which must stop by itself, and returns its exit code and
/// standard error.
fn run_daemon(world: &World, directory: &Path) -> (i32, String) {
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", arg(directory)]);
    (ran.code, ran.stderr)
}

fn files(directory: &Path) -> Vec<String> {
    let mut files: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    files
}

/// A database a stopped daemon of this build left.
fn own() -> Vec<u8> {
    let mut world = World::new();
    world.stop();
    fs::read(database(&world)).unwrap()
}

#[test]
fn a_store_the_daemon_refuses_ends_daemon_run_with_exit_8_and_stays_untouched() {
    let sql = |sql: &str| {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("made");
        let made = Connection::open(&path).unwrap();
        made.execute_batch(sql).unwrap();
        made.close().unwrap();
        fs::read(path).unwrap()
    };
    let own = own();
    let with_schema = |schema: u32| {
        let mut bytes = own.clone();
        bytes[60..64].copy_from_slice(&schema.to_be_bytes());
        bytes
    };
    let own_changed = |range: Range<usize>, to: u8| {
        let mut bytes = own.clone();
        bytes[range].fill(to);
        bytes
    };
    let schema = build().schema;
    let databases = [
        ("empty", vec![], "store-not-a-database"),
        ("no database", b"mail".repeat(100), "store-not-a-database"),
        (
            "foreign",
            sql("CREATE TABLE records (id)"),
            "store-not-records",
        ),
        (
            "foreign with the records schema number",
            sql("PRAGMA user_version = 1; CREATE TABLE records (id)"),
            "store-not-records",
        ),
        (
            "with a write-ahead log",
            own_changed(18..20, 2),
            "store-write-ahead-log",
        ),
        ("newer", with_schema(schema + 1), "store-unknown-schema"),
        ("without a schema", with_schema(0), "store-unknown-schema"),
        (
            "damaged in a table",
            own_changed(4096..4196, 0xff),
            "store-damaged",
        ),
        (
            "cut short",
            own[..own.len() - 4096].to_vec(),
            "store-damaged",
        ),
    ];
    for (case, bytes, word) in databases {
        let mut world = World::new();
        world.stop();
        let directory = world.daemon_directory();
        fs::write(database(&world), &bytes).unwrap();

        let (code, stderr) = run_daemon(&world, &directory);

        assert_eq!(code, 8, "{case}: {stderr}");
        assert!(
            stderr.contains(&format!("forge-records: {word}: records.sqlite3 ")),
            "{case}: {stderr}"
        );
        assert!(stderr.contains("left untouched"), "{case}: {stderr}");
        assert!(stderr.contains("Restore a backup"), "{case}: {stderr}");
        assert_eq!(fs::read(database(&world)).unwrap(), bytes, "{case}");
        assert_eq!(
            files(&directory),
            ["records.lock", "records.sqlite3"],
            "{case}"
        );
    }
}

#[test]
fn a_missing_store_with_something_left_of_it_ends_daemon_run_with_exit_8() {
    let remains = [
        ("backups/made-by-hand", "backups exist"),
        ("records.sqlite3-journal", "unfinished transaction"),
    ];
    for (remaining, reason) in remains {
        let mut world = World::new();
        world.stop();
        let directory = world.daemon_directory();
        fs::remove_file(database(&world)).unwrap();
        fs::create_dir(directory.join("backups")).unwrap();
        fs::write(directory.join(remaining), "mail").unwrap();
        let before = files(&directory);

        let (code, stderr) = run_daemon(&world, &directory);

        assert_eq!(code, 8, "{reason}: {stderr}");
        assert!(
            stderr.contains("forge-records: store-missing: records.sqlite3 is missing"),
            "{reason}: {stderr}"
        );
        assert!(stderr.contains(reason), "{reason}: {stderr}");
        assert_eq!(files(&directory), before);
        assert_eq!(fs::read(directory.join(remaining)).unwrap(), b"mail");
    }
}

#[test]
fn other_start_failures_are_ordinary_exits() {
    let mut world = World::new();
    world.stop();
    let directory = world.daemon_directory();

    // A held lock: another daemon runs, and a restart may well succeed.
    let lock = File::open(directory.join("records.lock")).unwrap();
    lock.lock().unwrap();
    let (code, stderr) = run_daemon(&world, &directory);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("already runs"), "{stderr}");
    lock.unlock().unwrap();

    // Something at the socket's path that is no socket.
    fs::write(world.socket(), "not a socket").unwrap();
    let (code, stderr) = run_daemon(&world, &directory);
    assert_ne!(code, 0, "{stderr}");
    assert_ne!(code, 8, "{stderr}");
    fs::remove_file(world.socket()).unwrap();

    // No database could be made: what is wrong is not the store.
    fs::remove_file(database(&world)).unwrap();
    fs::create_dir(database(&world)).unwrap();
    let (code, stderr) = run_daemon(&world, &directory);
    assert_ne!(code, 0, "{stderr}");
    assert_ne!(code, 8, "{stderr}");

    // A directory the daemon may not use.
    let unusable = world.root().join("file");
    fs::write(&unusable, "not a directory").unwrap();
    let (code, stderr) = run_daemon(&world, &unusable.join("daemon"));
    assert_ne!(code, 0, "{stderr}");
    assert_ne!(code, 8, "{stderr}");
}

#[test]
fn the_document_that_a_refused_store_points_to_has_that_heading() {
    let mut world = World::new();
    world.stop();
    fs::write(database(&world), "foreign").unwrap();
    let (_, stderr) = run_daemon(&world, &world.daemon_directory());
    let pointer = stderr
        .split("See ")
        .nth(1)
        .and_then(|rest| rest.trim_end().strip_suffix(" of the Forge repository."))
        .unwrap_or_else(|| panic!("{stderr}"));
    let (heading, document) = pointer.split_once(" in ").unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let document = fs::read_to_string(repository.join(document)).unwrap();
    let heading = format!("## {heading}");
    assert!(document.lines().any(|line| line == heading), "{heading}");
}
