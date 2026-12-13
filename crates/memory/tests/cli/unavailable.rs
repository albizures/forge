//! With no daemon, every command fails after a bounded retry and says why and who can start one.
use crate::support::{World, short};
use forge_memory::Limits;
use std::{
    io::Read,
    os::unix::net::UnixListener,
    time::{Duration, Instant},
};

/// Every command that needs the daemon.
const COMMANDS: &[&[&str]] = &[
    &["add", "--summary", "fact", "--no-projects"],
    &["show", "1"],
    &["list"],
    &["edit", "1", "--no-projects"],
    &["confirm", "1"],
    &["remove", "1"],
    &["index"],
    &["project", "add", "factory"],
    &["project", "list"],
    &["project", "remove", "factory"],
    &["daemon", "status"],
];

const START: &str = "Ask the Operator to run forgeup start memory.";

#[test]
fn no_socket_is_told_on_every_command() {
    let world = World::without_daemon();
    let expected =
        format!("no socket: there is no ~/daemon/memory.sock, so no daemon runs there. {START}");
    for args in COMMANDS {
        let ran = world.person().run_with(short(), args);
        assert_eq!(
            ran.refused(6, "daemon-unavailable"),
            format!("{expected}\n")
        );
        let ran = world
            .person()
            .run_with(short(), &[*args, &["--json"]].concat());
        assert_eq!(ran.refused_json(6, "daemon-unavailable"), expected);
    }
    // The CLI made nothing: it never starts a daemon and never opens the store.
    assert!(!world.daemon_directory().exists());
}

#[test]
fn a_stale_socket_is_told_on_every_command() {
    let world = World::without_daemon();
    // Left by a process of its own. A socket that this one bound could still be open for a moment, in
    // a program that another test is starting.
    world.daemon_process().kill();
    let files = || {
        let files = std::fs::read_dir(world.daemon_directory()).unwrap();
        let mut files: Vec<_> = files.map(|entry| entry.unwrap().file_name()).collect();
        files.sort();
        files
    };
    let left = files();
    assert!(left.contains(&"memory.sock".into()), "{left:?}");
    let expected =
        format!("stale socket: the daemon that made ~/daemon/memory.sock no longer runs. {START}");
    for args in COMMANDS {
        let ran = world.person().run_with(short(), args);
        assert_eq!(
            ran.refused(6, "daemon-unavailable"),
            format!("{expected}\n")
        );
        let ran = world
            .person()
            .run_with(short(), &[*args, &["--json"]].concat());
        assert_eq!(ran.refused_json(6, "daemon-unavailable"), expected);
    }
    assert_eq!(files(), left);
}

#[test]
fn the_retry_is_bounded_and_5_seconds_by_default() {
    assert_eq!(Limits::default().unavailable, Duration::from_secs(5));
    let world = World::without_daemon();
    let started = Instant::now();
    world
        .person()
        .run_with(short(), &["project", "list"])
        .refused(6, "daemon-unavailable");
    let waited = started.elapsed();
    assert!(waited >= short().unavailable, "{waited:?}");
    assert!(waited < Duration::from_secs(5), "{waited:?}");
}

#[test]
fn a_daemon_that_starts_in_time_is_found() {
    let mut world = World::without_daemon();
    let caller = world.person();
    let command = std::thread::spawn(move || caller.run(&["project", "list"]));
    world.start(Limits::default());
    command.join().unwrap().ok();
}

/// A daemon that had the request may have done it, so a connection closed before the answer is
/// not reported as no daemon running, and the request is not sent again.
#[test]
fn a_connection_closed_before_the_answer_says_the_operation_may_have_completed() {
    let world = World::without_daemon();
    std::fs::create_dir(world.daemon_directory()).unwrap();
    let listener = UnixListener::bind(world.socket()).unwrap();
    let closer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request).unwrap();
        drop(stream);
        // A second request would be a resend.
        listener.set_nonblocking(true).unwrap();
        std::thread::sleep(short().unavailable * 2);
        listener.accept().is_err()
    });
    let message = world
        .person()
        .run_with(short(), &["project", "list", "--json"])
        .refused_json(6, "daemon-unavailable");
    assert_eq!(
        message,
        "the daemon on ~/daemon/memory.sock closed the connection before answering, so the operation may have completed. Check with forgeup status, and look, such as with forge-memory list, before running it again."
    );
    assert!(closer.join().unwrap(), "the request was sent again");
}
