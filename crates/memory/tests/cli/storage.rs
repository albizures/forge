//! What the daemon refuses to touch, and how `daemon run` ends then: exit 8 for a store that needs
//! the Operator, an ordinary nonzero exit for everything else.
use crate::support::{World, arg, short};
use forge_memory::{Build, Clock, Daemon, DaemonConfig, Failure, Limits, Word};
use rusqlite::Connection;
use std::{
    fs::{self, File},
    ops::Range,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

/// Where every refusal of a database sends the Operator, beside the hint that names a command.
const INSTRUCTIONS: &str =
    " See Restore a backup in crates/memory/README.md of the Forge repository.";
const HINT: &str = "forgeup stop memory";

fn database(world: &World) -> PathBuf {
    world.daemon_directory().join("memory.sqlite3")
}

/// Starts a daemon that must not start.
fn refused_start(world: &World) -> Failure {
    Daemon::start(DaemonConfig {
        directory: world.daemon_directory(),
        limits: short(),
        build: Build::current(),
        clock: Clock::default(),
    })
    .err()
    .expect("a refusal")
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

#[test]
fn the_database_uses_a_rollback_journal() {
    let mut world = World::new();
    world.person().run(&["project", "add", "factory"]).ok();
    world.stop();
    // The header's file format numbers: 1 is a rollback journal, 2 a write-ahead log.
    let header = fs::read(database(&world)).unwrap();
    assert_eq!(header[18..20], [1, 1]);
}

#[test]
fn a_database_that_is_not_its_own_is_refused_untouched_with_exit_8() {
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
    let own_changed = |range: Range<usize>, to: u8| {
        let mut bytes = own.clone();
        bytes[range].fill(to);
        bytes
    };
    let schema = Build::current().schema;
    let databases = [
        ("empty", vec![], "is not a database"),
        ("no database", b"mail".repeat(100), "is not a database"),
        (
            "foreign",
            sql("CREATE TABLE records (id)"),
            "is not a memory database",
        ),
        (
            "foreign with the memory schema number",
            sql("PRAGMA user_version = 1; CREATE TABLE records (id)"),
            "is not a memory database",
        ),
        (
            "foreign with a write-ahead log",
            sql("PRAGMA journal_mode = WAL; CREATE TABLE records (id)"),
            "is not a memory database",
        ),
        ("newer", with_schema(schema + 1), "has schema"),
        ("without a schema", with_schema(0), "has schema 0"),
        (
            "with an impossible schema",
            with_schema(u32::MAX),
            "has schema",
        ),
        (
            "with a write-ahead log",
            own_changed(18..20, 2),
            "write-ahead log",
        ),
        (
            "damaged in its schema",
            own_changed(100..200, 0xff),
            "is damaged",
        ),
        (
            "damaged in a table",
            own_changed(4096..4196, 0xff),
            "is damaged",
        ),
        ("cut short", own[..own.len() - 4096].to_vec(), "is damaged"),
    ];
    for (case, bytes, reason) in databases {
        let mut world = World::new();
        world.stop();
        let directory = world.daemon_directory();
        fs::write(database(&world), &bytes).unwrap();

        let refused = refused_start(&world);
        assert_eq!(refused.word, Word::StoreRefused, "{case}: {refused}");
        assert!(refused.message.contains(reason), "{case}: {refused}");
        assert!(refused.message.contains("left untouched"), "{refused}");
        assert!(refused.message.ends_with(INSTRUCTIONS), "{case}: {refused}");
        assert_eq!(refused.hint.as_deref(), Some(HINT), "{case}");

        let (code, stderr) = run_daemon(&world, &directory);
        assert_eq!(code, 8, "{case}: {stderr}");
        assert!(
            stderr.contains("forge-memory: store-refused: memory.sqlite3 "),
            "{case}: {stderr}"
        );
        assert_eq!(fs::read(database(&world)).unwrap(), bytes, "{case}");
        assert_eq!(
            files(&directory),
            ["memory.lock", "memory.sqlite3"],
            "{case}"
        );
    }
}

#[test]
fn an_interrupted_creation_is_done_again() {
    let mut world = World::new();
    world.stop();
    fs::remove_file(database(&world)).unwrap();
    fs::write(world.daemon_directory().join("memory.sqlite3.new"), "half").unwrap();
    world.start(Limits::default());
    world.person().run(&["project", "list"]).ok();
}

#[test]
fn a_missing_database_is_not_replaced_when_something_remains_of_it() {
    let remains = [
        ("backups/made-by-hand", "backups exist"),
        ("memory.sqlite3-journal", "unfinished transaction"),
    ];
    for (remaining, reason) in remains {
        let mut world = World::new();
        world.stop();
        let directory = world.daemon_directory();
        fs::remove_file(database(&world)).unwrap();
        fs::create_dir(directory.join("backups")).unwrap();
        // Without anything in it, the directory for backups means nothing.
        world.start(Limits::default());
        world.stop();
        fs::remove_file(database(&world)).unwrap();
        fs::write(directory.join(remaining), "mail").unwrap();
        let before = files(&directory);

        let refused = refused_start(&world);
        assert_eq!(refused.word, Word::StoreRefused, "{refused}");
        assert!(refused.message.contains(reason), "{refused}");
        assert!(refused.message.ends_with(INSTRUCTIONS), "{refused}");
        assert_eq!(refused.hint.as_deref(), Some(HINT));
        let (code, stderr) = run_daemon(&world, &directory);
        assert_eq!(code, 8, "{reason}: {stderr}");
        assert_eq!(files(&directory), before);
        assert_eq!(fs::read(directory.join(remaining)).unwrap(), b"mail");
    }
}

#[test]
fn a_link_to_a_missing_database_is_not_replaced() {
    let mut world = World::new();
    world.stop();
    fs::remove_file(database(&world)).unwrap();
    symlink("/nowhere/memory.sqlite3", database(&world)).unwrap();
    assert_eq!(refused_start(&world).word, Word::StorageError);
    assert!(database(&world).is_symlink());
}

#[test]
fn other_start_failures_are_ordinary_exits() {
    let mut world = World::new();
    world.stop();
    let directory = world.daemon_directory();

    // A held lock: another daemon runs, and a restart may well succeed.
    let lock = File::open(directory.join("memory.lock")).unwrap();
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
}

#[test]
fn the_lock_comes_before_the_database_and_the_database_before_the_socket() {
    let mut world = World::new();
    world.stop();
    fs::write(database(&world), "not a database").unwrap();
    // Each step would refuse, so the refusal shows which came first.
    fs::write(world.socket(), "not a socket").unwrap();

    let lock = File::open(world.daemon_directory().join("memory.lock")).unwrap();
    lock.lock().unwrap();
    let refused = refused_start(&world);
    assert!(refused.message.contains("already runs"), "{refused}");
    lock.unlock().unwrap();

    let refused = refused_start(&world);
    assert!(refused.message.contains("not a database"), "{refused}");
    fs::remove_file(database(&world)).unwrap();

    let refused = refused_start(&world);
    assert!(refused.message.contains("not a socket"), "{refused}");
}

#[test]
fn the_document_that_a_refused_database_points_to_has_that_heading() {
    let mut world = World::new();
    world.stop();
    fs::write(database(&world), "foreign").unwrap();
    let refused = refused_start(&world).message;
    let (_, pointer) = refused.split_once(" See ").unwrap();
    let (heading, document) = pointer
        .strip_suffix(" of the Forge repository.")
        .and_then(|rest| rest.split_once(" in "))
        .unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let document = fs::read_to_string(repository.join(document)).unwrap();
    let heading = format!("## {heading}");
    assert!(document.lines().any(|line| line == heading), "{heading}");
}
