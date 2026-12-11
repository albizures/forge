//! What is stored, and what the daemon refuses to touch.
use crate::support::{DaemonProcess, World, short};
use forge_broker::{Daemon, DaemonConfig, Failure, Limits, Word};
use rusqlite::Connection;
use std::{
    fs::{self, File},
    ops::Range,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

fn database(world: &World) -> PathBuf {
    world.daemon_directory().join("broker.sqlite3")
}

/// Starts a daemon that must not start.
fn refused_start(world: &World) -> Failure {
    Daemon::start(DaemonConfig {
        directory: world.daemon_directory(),
        limits: short(),
        build: forge_broker::Build::current(),
    })
    .err()
    .expect("a refusal")
}

/// Runs the built binary's `daemon run`, which must stop by itself, and returns its exit code.
fn run_daemon(world: &World, directory: &Path) -> i32 {
    world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()])
        .code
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
fn what_was_acknowledged_survives_a_kill() {
    let mut world = World::without_daemon();
    let daemon = world.daemon_process();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    daemon.kill();
    world.start(Limits::default());
    world.person().run(&["participants", "planner"]).ok();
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
        world.person().run(&["participants"]).failed(6),
        "storage error: the daemon could not read its database (the database is locked).\n"
    );
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        world.person().run(&["participants"]).ok(),
        "no Participants are registered\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_write_error_fails_the_command_and_not_the_daemon() {
    use rustix::process::{Pid, Resource, Rlimit, getrlimit, prlimit};
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let run = world
        .person()
        .command(&["daemon", "run", "--dir", directory.to_str().unwrap()]);
    // Writing past the limit set below is an error to the daemon, not a signal.
    let mut ignoring = std::process::Command::new("/bin/sh");
    ignoring
        .args(["-c", r#"trap "" XFSZ && exec "$0" "$@""#])
        .arg(run.get_program())
        .args(run.get_args())
        .env_clear()
        .envs(
            run.get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        );
    let daemon = DaemonProcess::spawn(ignoring);
    world
        .claude("agent-0")
        .run(&["register", "--name", "agent-0"])
        .ok();

    // The database can be rewritten but hardly grow, as on a nearly full disk. Its journal may
    // need to be a little larger than it is.
    let pid = Pid::from_raw(daemon.pid().try_into().unwrap());
    let limit = Rlimit {
        current: Some(fs::metadata(database(&world)).unwrap().len() + 16 * 1024),
        ..getrlimit(Resource::Fsize)
    };
    let unlimited = prlimit(pid, Resource::Fsize, limit).unwrap();

    let mut accepted = 1;
    let refused = loop {
        let name = format!("agent-{accepted}");
        let ran = world.claude(&name).run(&["register", "--name", &name]);
        if ran.code != 0 {
            break ran.failed(6);
        }
        accepted += 1;
        assert!(accepted < 1000, "the database never grew");
    };
    assert!(
        refused.starts_with("storage error: the daemon could not store this ("),
        "{refused}"
    );
    assert!(refused.ends_with("). Nothing was accepted.\n"), "{refused}");
    let listed = |name: &str| world.person().run(&["participants", name]).code;
    assert_eq!(listed(&format!("agent-{}", accepted - 1)), 0);
    assert_eq!(listed(&format!("agent-{accepted}")), 1);

    prlimit(pid, Resource::Fsize, unlimited).unwrap();
    let name = format!("agent-{accepted}");
    world.claude(&name).run(&["register", "--name", &name]).ok();
    let log = daemon.terminate().failed(0);
    assert!(log.contains("storage error"), "{log}");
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
    let own_changed = |range: Range<usize>, to: u8| {
        let mut bytes = own.clone();
        bytes[range].fill(to);
        bytes
    };
    let databases = [
        ("empty", vec![]),
        ("no database", b"mail".repeat(100)),
        ("foreign", sql("CREATE TABLE records (id)")),
        (
            "foreign with the broker's schema number",
            sql("PRAGMA user_version = 3; CREATE TABLE records (id)"),
        ),
        (
            "foreign with a write-ahead log",
            sql("PRAGMA journal_mode = WAL; CREATE TABLE records (id)"),
        ),
        ("newer", with_schema(4)),
        ("without a schema", with_schema(0)),
        ("with an impossible schema", with_schema(u32::MAX)),
        ("with a write-ahead log", own_changed(18..20, 2)),
        ("damaged in its schema", own_changed(100..200, 0xff)),
        ("damaged in a table", own_changed(4096..4196, 0xff)),
        ("cut short", own[..own.len() - 4096].to_vec()),
    ];
    for (case, bytes) in databases {
        let mut world = World::new();
        world.stop();
        let directory = world.daemon_directory();
        fs::write(database(&world), &bytes).unwrap();
        let refused = refused_start(&world);
        assert_eq!(refused.word, Word::StoreRefused, "{case}: {refused}");
        assert_eq!(run_daemon(&world, &directory), 8, "{case}");
        assert!(refused.message.contains("left untouched"), "{refused}");
        assert_eq!(
            refused.next.as_deref(),
            Some("see Restore a backup in crates/broker/README.md of the Forge repository."),
            "{case}"
        );
        assert_eq!(fs::read(database(&world)).unwrap(), bytes, "{case}");
        assert_eq!(
            files(&directory),
            ["broker.lock", "broker.sqlite3"],
            "{case}"
        );
    }
}

#[test]
fn an_interrupted_creation_is_done_again() {
    let mut world = World::new();
    world.stop();
    fs::remove_file(database(&world)).unwrap();
    fs::write(world.daemon_directory().join("broker.sqlite3.new"), "half").unwrap();
    world.start(Limits::default());
    world.person().run(&["participants"]).ok();
}

#[test]
fn a_missing_database_is_not_replaced_when_something_remains_of_it() {
    let instructions = "see Restore a backup in crates/broker/README.md of the Forge repository.";
    let remains = [
        ("backups/made-by-hand", "backups exist"),
        ("broker.sqlite3-journal", "unfinished transaction"),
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
        assert_eq!(run_daemon(&world, &directory), 8, "{reason}");
        assert!(refused.message.contains(reason), "{refused}");
        assert_eq!(refused.next.as_deref(), Some(instructions));
        assert_eq!(files(&directory), before);
        assert_eq!(fs::read(directory.join(remaining)).unwrap(), b"mail");
    }
}

#[test]
fn a_link_to_a_missing_database_is_not_replaced() {
    let mut world = World::new();
    world.stop();
    fs::remove_file(database(&world)).unwrap();
    symlink("/nowhere/broker.sqlite3", database(&world)).unwrap();
    assert_eq!(refused_start(&world).word, Word::StorageError);
    assert!(database(&world).is_symlink());
}

#[test]
fn the_lock_comes_before_the_database_and_the_database_before_the_socket() {
    let mut world = World::new();
    world.stop();
    fs::write(database(&world), "not a database").unwrap();
    // Each step would refuse, so the refusal shows which came first.
    fs::write(world.socket(), "not a socket").unwrap();

    let lock = File::open(world.daemon_directory().join("broker.lock")).unwrap();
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
    let pointer = refused_start(&world).next.unwrap();
    let (heading, document) = pointer
        .strip_prefix("see ")
        .and_then(|rest| rest.strip_suffix(" of the Forge repository."))
        .and_then(|rest| rest.split_once(" in "))
        .unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let document = fs::read_to_string(repository.join(document)).unwrap();
    let heading = format!("## {heading}");
    assert!(document.lines().any(|line| line == heading), "{heading}");
}
