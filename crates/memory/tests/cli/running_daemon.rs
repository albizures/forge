//! The daemon as a process: its log, its signals and its exit.
use crate::support::{DaemonProcess, World, arg};
use std::process::Command;

#[test]
fn sigterm_and_sigint_stop_it_cleanly_with_exit_0() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    for stop in [DaemonProcess::terminate, DaemonProcess::interrupt] {
        let daemon = DaemonProcess::start(&world.person(), &["--dir", arg(&directory)]);
        world.person().run(&["project", "list"]).ok();
        let log = stop(daemon).failed(0);
        assert!(log.contains("stopped"), "{log}");
        assert!(!world.socket().exists());
    }
}

#[test]
fn it_needs_no_environment() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let mut command = world
        .person()
        .command(&["daemon", "run", "--dir", arg(&directory)]);
    command.env_clear();
    let daemon = DaemonProcess::spawn(command);
    world.person().run(&["project", "list"]).ok();
    daemon.terminate().failed(0);
}

#[test]
fn it_logs_ids_and_results_and_no_path_or_environment_value() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let person = world
        .person()
        .env("FORGE_MEMORY_LOG", "trace")
        .env("SECRET", "daemon-environment-value")
        .env("FORGE_IDENTITY", "token-environment-value");
    let daemon = DaemonProcess::start(&person, &["--dir", arg(&directory)]);
    let caller = world.person().env("SECRET", "client-environment-value");
    caller.run(&["project", "add", "factory"]).ok();
    caller.run(&["project", "add", "-bad"]).refused(2, "usage");
    caller
        .run(&["project", "add", "bad.id"])
        .refused(1, "invalid-id");
    let log = daemon.terminate().failed(0);
    for expected in [" started ", "factory", "invalid-id", "stopped"] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    assert!(!log.contains("environment-value"), "{log}");
    assert!(!log.contains(arg(&directory)), "{log}");
}

/// At the most talkative level, and for what is refused too.
#[test]
fn it_logs_no_summary_body_or_author() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let person = world.person().env("FORGE_MEMORY_LOG", "trace");
    let daemon = DaemonProcess::start(&person, &["--dir", arg(&directory)]);
    let add = |summary: &str, author: &str| {
        person.run(&[
            "add",
            "--no-projects",
            "--summary",
            summary,
            "--body",
            "private-body",
            "--author",
            author,
        ])
    };
    add("private-summary", "private-author").ok();
    add("private-summary", "private-author").refused(1, "memory-exists");
    add(&"private-summary".repeat(20), "private-author").refused(1, "invalid-summary");
    add("another", "private-author\n").refused(1, "invalid-author");
    person
        .run(&["confirm", "1", "--author", "private-author"])
        .ok();
    person.run(&["confirm", "7"]).refused(1, "unknown-memory");
    person.run(&["list", "--text", "private-text"]).ok();
    person.run(&["show", "1"]).ok();
    person.run(&["edit", "1", "--body", "private-edit"]).ok();
    person.run(&["remove", "1"]).ok();
    let log = daemon.terminate().failed(0);
    for expected in [
        "memory added memory=1",
        "memory confirmed memory=1",
        "memory edited memory=1",
        "memory removed memory=1",
        "memory-exists",
        "invalid-summary",
        "invalid-author",
        "unknown-memory",
    ] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    assert!(!log.contains("private"), "{log}");
}

#[test]
fn the_level_is_set_by_forge_memory_log() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let args = ["daemon", "run", "--dir", arg(&directory)];
    let refused = world
        .person()
        .env("FORGE_MEMORY_LOG", "secret-value")
        .run(&args)
        .refused(2, "usage");
    assert!(refused.starts_with("FORGE_MEMORY_LOG "), "{refused}");
    assert!(!refused.contains("secret-value"), "{refused}");

    // At `error` nothing is said, so the daemon is found by a command that waits for it.
    let mut quiet = world
        .person()
        .env("FORGE_MEMORY_LOG", "error")
        .command(&args)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let listed = world.person().run(&["project", "list"]);
    quiet.kill().unwrap();
    let log = quiet.wait_with_output().unwrap().stderr;
    listed.ok();
    assert_eq!(String::from_utf8(log).unwrap(), "");
}

/// The socket appears only once a signal would stop it cleanly, so SIGTERM sent the moment it
/// exists still gives exit 0 and leaves no socket behind.
#[test]
fn sigterm_as_soon_as_the_socket_appears_stops_it_cleanly() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    for _ in 0..20 {
        let mut daemon = world
            .person()
            .command(&["daemon", "run", "--dir", arg(&directory)])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let begun = std::time::Instant::now();
        while !world.socket().exists() {
            assert!(
                begun.elapsed() < std::time::Duration::from_secs(30),
                "no socket"
            );
            std::hint::spin_loop();
        }
        let pid = rustix::process::Pid::from_child(&daemon);
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
        let status = daemon.wait().unwrap();
        assert_eq!(status.code(), Some(0), "{status}");
        assert!(!world.socket().exists());
    }
}

/// Starts the daemon from a shell that ran this first.
fn started_after(world: &World, setup: &str) -> DaemonProcess {
    let directory = world.daemon_directory();
    let plain = world
        .person()
        .command(&["daemon", "run", "--dir", arg(&directory)]);
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", &format!("{setup}; exec \"$0\" \"$@\"")])
        .arg(plain.get_program())
        .args(plain.get_args())
        .env_clear()
        .envs(plain.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .current_dir(plain.get_current_dir().unwrap());
    DaemonProcess::spawn(command)
}

/// What is removed is gone for every reader by then, so only the log says that the file may still
/// hold it.
#[test]
fn a_failed_rewrite_of_the_database_is_logged_and_the_change_stands() {
    let mut world = World::new();
    let person = world.person();
    for summary in ["private-one", "private-two"] {
        person
            .run(&["add", "--no-projects", "--summary", summary])
            .ok();
    }
    world.stop();
    let database = world.daemon_directory().join("memory.sqlite3");
    let size = std::fs::metadata(database).unwrap().len();
    // No file may outgrow the database. The journal of one change fits in that, and the journal of
    // the rewrite, which holds every page and more, does not. `ulimit` counts 512 bytes each.
    let limit = format!("trap '' XFSZ; ulimit -f {}", size / 512);
    let daemon = started_after(&world, &limit);
    let removed = person.run(&["remove", "1"]).ok();
    assert!(removed.starts_with("removed Memory 1."), "{removed}");
    person.run(&["show", "1"]).refused(1, "unknown-memory");
    person
        .run(&["edit", "2", "--summary", "private-three"])
        .ok();
    let log = daemon.terminate().failed(0);
    let failed = log.matches("removed text may remain in the database file");
    assert_eq!(failed.count(), 2, "{log}");
    assert!(!log.contains("private"), "{log}");

    world.start(forge_memory::Limits::default());
    let shown = person.run(&["show", "2"]).ok();
    assert!(shown.contains("summary: private-three"), "{shown}");
}

/// Started by a shell whose umask lets everyone in, so only the daemon's own umask can keep what
/// it creates private: its store, socket and lock are owner-only.
#[test]
fn what_it_creates_is_owner_only_whatever_the_umask_it_inherits() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let daemon = started_after(&world, "umask 000");
    world.person().run(&["project", "list"]).ok();
    let mut found = 0;
    for entry in std::fs::read_dir(&directory).unwrap() {
        let path = entry.unwrap().path();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{} is {mode:o}", path.display());
        found += 1;
    }
    assert!(found >= 3, "only {found} entries");
    daemon.terminate().failed(0);
}
