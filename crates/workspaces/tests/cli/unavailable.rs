//! With no daemon, every command fails after a bounded retry and says why and who can start one.
use crate::support::{World, arg, short};
use forge_workspaces::Limits;
use std::{
    io::Read,
    os::unix::net::UnixListener,
    time::{Duration, Instant},
};

/// Every command that needs the daemon.
fn commands(world: &World) -> Vec<Vec<String>> {
    let root = world.root().join("roots");
    [
        vec!["workspace", "add", "factory", arg(&root)],
        vec!["workspace", "add", "factory"],
        vec!["workspace", "list"],
        vec!["daemon", "status"],
    ]
    .into_iter()
    .map(|args| args.into_iter().map(str::to_owned).collect())
    .collect()
}

fn strs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

const START: &str = "Ask the Operator to run forgeup start workspaces.";

#[test]
fn no_socket_is_told_on_every_command() {
    let world = World::without_daemon();
    let expected = format!(
        "no socket: there is no ~/daemon/workspaces.sock, so no daemon runs there. {START}"
    );
    for args in commands(&world) {
        let args = strs(&args);
        let ran = world.person().run_with(short(), &args);
        assert_eq!(
            ran.refused(6, "daemon-unavailable"),
            format!("{expected}\n")
        );
        let ran = world
            .person()
            .run_with(short(), &[&args[..], &["--json"]].concat());
        assert_eq!(ran.refused_json(6, "daemon-unavailable"), expected);
    }
    // The CLI made nothing: it never starts a daemon and never opens the store.
    assert!(!world.daemon_directory().exists());
}

#[test]
fn a_stale_socket_is_told_on_every_command() {
    let world = World::without_daemon();
    std::fs::create_dir(world.daemon_directory()).unwrap();
    drop(UnixListener::bind(world.socket()).unwrap());
    let expected = format!(
        "stale socket: the daemon that made ~/daemon/workspaces.sock no longer runs. {START}"
    );
    for args in commands(&world) {
        let args = strs(&args);
        let ran = world.person().run_with(short(), &args);
        assert_eq!(
            ran.refused(6, "daemon-unavailable"),
            format!("{expected}\n")
        );
        let ran = world
            .person()
            .run_with(short(), &[&args[..], &["--json"]].concat());
        assert_eq!(ran.refused_json(6, "daemon-unavailable"), expected);
    }
    let left: Vec<_> = std::fs::read_dir(world.daemon_directory())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["workspaces.sock"]);
}

#[test]
fn the_retry_is_bounded_and_5_seconds_by_default() {
    assert_eq!(Limits::default().unavailable, Duration::from_secs(5));
    let world = World::without_daemon();
    let started = Instant::now();
    world
        .person()
        .run_with(short(), &["workspace", "list"])
        .refused(6, "daemon-unavailable");
    let waited = started.elapsed();
    assert!(waited >= short().unavailable, "{waited:?}");
    assert!(waited < Duration::from_secs(5), "{waited:?}");
}

#[test]
fn a_daemon_that_starts_in_time_is_found() {
    let mut world = World::without_daemon();
    let caller = world.person();
    let command = std::thread::spawn(move || caller.run(&["workspace", "list"]));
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
        .run_with(short(), &["workspace", "list", "--json"])
        .refused_json(6, "daemon-unavailable");
    assert_eq!(
        message,
        "the daemon on ~/daemon/workspaces.sock closed the connection before answering, so the operation may have completed. Check with forgeup status, and look, such as with forge-workspaces worktree info, before running it again."
    );
    assert!(closer.join().unwrap(), "the request was sent again");
}
