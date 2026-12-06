//! The daemon as a process: its log and its exit.
#[cfg(target_os = "linux")]
use crate::support::Shell;
use crate::support::{DaemonProcess, World};

#[test]
fn it_logs_names_and_results_and_no_environment_value() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let args = ["--dir", directory.to_str().unwrap()];
    let person = world
        .person()
        .env("FORGE_BROKER_LOG", "trace")
        .env("SECRET", "daemon-environment-value");
    let daemon = DaemonProcess::start(&person, &args);
    let agent = world
        .claude("session-environment-value")
        .env("SECRET", "client-environment-value")
        .env("HERDR_SOCKET_PATH", "/no/herdr-environment-value");
    agent.run(&["register", "--name", "planner"]).ok();
    agent.run(&["register", "--name", "other"]).failed(1);
    agent.run(&["agents"]).ok();
    let log = daemon.terminate().failed(0);
    for expected in [
        " started ",
        "herdr",
        "registered",
        "planner",
        "refused",
        "stopped",
    ] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    assert!(!log.contains("environment-value"), "{log}");
    assert!(!log.contains(world.root().to_str().unwrap()), "{log}");
}

#[test]
fn the_level_is_set_by_forge_broker_log() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let args = ["daemon", "run", "--dir", directory.to_str().unwrap()];
    let refused = world
        .person()
        .env("FORGE_BROKER_LOG", "secret-value")
        .run(&args)
        .failed(2);
    assert!(refused.starts_with("usage: FORGE_BROKER_LOG "), "{refused}");
    assert!(!refused.contains("secret-value"), "{refused}");
    // The old name is not read.
    let ignored = DaemonProcess::start(
        &world.person().env("BROKER_LOG", "secret-value"),
        &args[2..],
    );
    world.person().run(&["agents"]).ok();
    ignored.terminate().failed(0);

    // At `error` nothing is said, so the daemon is found by a command that waits for it.
    let mut quiet = world
        .person()
        .env("FORGE_BROKER_LOG", "error")
        .command(&args)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let listed = world.person().run(&["agents"]);
    quiet.kill().unwrap();
    let log = quiet.wait_with_output().unwrap().stderr;
    listed.ok();
    assert_eq!(String::from_utf8(log).unwrap(), "");
}

#[cfg(target_os = "linux")]
#[test]
fn it_has_no_tcp_listener() {
    let world = World::without_daemon();
    let daemon = world.daemon_process();
    let process = std::path::PathBuf::from(format!("/proc/{}", daemon.pid()));
    let inodes: Vec<String> = std::fs::read_dir(process.join("fd"))
        .unwrap()
        .filter_map(|entry| std::fs::read_link(entry.unwrap().path()).ok())
        .filter_map(|target| {
            let target = target.to_str()?;
            Some(
                target
                    .strip_prefix("socket:[")?
                    .strip_suffix(']')?
                    .to_owned(),
            )
        })
        .collect();
    let listed = |table: &str| {
        let table = std::fs::read_to_string(process.join("net").join(table)).unwrap_or_default();
        table
            .split_whitespace()
            .filter(|word| inodes.iter().any(|inode| inode == word))
            .count()
    };
    assert_eq!(listed("tcp") + listed("tcp6"), 0);
    assert!(listed("unix") > 0);
}

#[test]
fn it_logs_references_and_sizes_and_no_body() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let person = world.person().env("FORGE_BROKER_LOG", "trace");
    let daemon = DaemonProcess::start(&person, &["--dir", directory.to_str().unwrap()]);
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    planner.send("reviewer", "stored-body");
    planner
        .run_input(&["send", "nobody"], "refused-body")
        .failed(1);
    planner.run_input(&["send", "c9"], "refused-body").failed(1);
    world
        .claude("s1")
        .run_input(&["send", "reviewer"], "refused-body")
        .failed(5);
    reviewer.run(&["inbox"]).ok();
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run(&["read", "c1.1"]).ok();
    planner.request("c1", "requested-body");
    reviewer.run(&["wait", "c1"]).ok();
    reviewer.run(&["wait", "c1.2"]).failed(1);
    planner.run(&["wait", "c1.2", "--timeout", "1s"]);
    reviewer
        .run_input(&["reply", "c1.2"], "early-body")
        .failed(1);
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run_input(&["reply", "c1.2"], "replied-body").ok();
    reviewer
        .run_input(&["reply", "c1.2"], "second-body")
        .failed(1);
    let log = daemon.terminate().failed(0);
    for expected in [
        "c1.1",
        "bytes=11",
        "refused",
        "marked read",
        "replied",
        "c1.3",
    ] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    assert!(!log.contains("-body"), "{log}");
    assert!(!log.contains("session-of"), "{log}");
}

#[cfg(target_os = "linux")]
#[test]
fn it_logs_spawns_and_neither_instructions_nor_arguments() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let person = world.person().env("FORGE_BROKER_LOG", "trace");
    let daemon = DaemonProcess::start(&person, &["--dir", directory.to_str().unwrap()]);
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    let spawn = [
        "spawn",
        "claude",
        "--name",
        "fixer",
        "--",
        "--model",
        "native-argument",
    ];
    planner.run_input(&spawn, "given-instructions").ok();
    planner.run_input(&spawn, "given-instructions").failed(1);
    let account = world.root().join("account-environment-value");
    std::fs::create_dir(&account).unwrap();
    let operator = world.operator().env("CLAUDE_CONFIG_DIR", account);
    operator
        .run_input(
            &[
                "spawn",
                "claude",
                "--operator",
                "--skip-trust-check",
                "--",
                "--model=native-argument",
            ],
            "given-instructions",
        )
        .ok();
    world.child(&herdr).run(&["instructions"]).ok();
    let session = herdr.chosen_session();
    herdr.answer(|_| Some("native-argument given-instructions".to_owned()));
    planner
        .run_input(&["spawn", "claude"], "given-instructions")
        .failed(1);
    let log = daemon.terminate().failed(0);
    for expected in [
        "spawning", "fixer", "bytes=18", "w1:p7", "started", "refused",
    ] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    let root = world.root().to_str().unwrap();
    for hidden in [
        "native-argument",
        "given-instructions",
        "environment-value",
        &session[..8],
        root,
    ] {
        assert!(!log.contains(hidden), "{hidden} in {log}");
    }
}
