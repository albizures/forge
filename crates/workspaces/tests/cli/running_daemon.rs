//! The daemon as a process: its log, its signals and its exit.
use crate::support::{DaemonProcess, World, arg};

#[test]
fn sigterm_and_sigint_stop_it_cleanly_with_exit_0() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    for stop in [DaemonProcess::terminate, DaemonProcess::interrupt] {
        let daemon = DaemonProcess::start(&world.person(), &["--dir", arg(&directory)]);
        world.person().run(&["workspace", "list"]).ok();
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
    world.person().run(&["workspace", "list"]).ok();
    daemon.terminate().failed(0);
}

#[test]
fn it_logs_ids_and_results_and_no_path_or_environment_value() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let person = world
        .person()
        .env("FORGE_WORKSPACES_LOG", "trace")
        .env("SECRET", "daemon-environment-value");
    let daemon = DaemonProcess::start(&person, &["--dir", arg(&directory)]);
    let root = world.new_root("secret-root-folder");
    let caller = world.person().env("SECRET", "client-environment-value");
    caller
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();
    caller
        .run(&["workspace", "add", "-bad"])
        .refused(2, "usage");
    caller
        .run(&["workspace", "add", "bad.id", arg(&root)])
        .refused(1, "invalid-id");
    let log = daemon.terminate().failed(0);
    for expected in [" started ", "factory", "invalid-id", "stopped"] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    assert!(!log.contains("environment-value"), "{log}");
    assert!(!log.contains("secret-root-folder"), "{log}");
}

#[test]
fn the_level_is_set_by_forge_workspaces_log() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let args = ["daemon", "run", "--dir", arg(&directory)];
    let refused = world
        .person()
        .env("FORGE_WORKSPACES_LOG", "secret-value")
        .run(&args)
        .refused(2, "usage");
    assert!(refused.starts_with("FORGE_WORKSPACES_LOG "), "{refused}");
    assert!(!refused.contains("secret-value"), "{refused}");

    // At `error` nothing is said, so the daemon is found by a command that waits for it.
    let mut quiet = world
        .person()
        .env("FORGE_WORKSPACES_LOG", "error")
        .command(&args)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let listed = world.person().run(&["workspace", "list"]);
    quiet.kill().unwrap();
    let log = quiet.wait_with_output().unwrap().stderr;
    listed.ok();
    assert_eq!(String::from_utf8(log).unwrap(), "");
}
