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

/// The socket appears only once a signal would stop it cleanly, so SIGTERM sent the moment it
/// exists still gives exit 0 and leaves no socket behind.
#[test]
fn sigterm_as_soon_as_the_socket_appears_stops_it_cleanly() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    for _ in 0..20 {
        let mut daemon = world
            .person()
            .command(&["daemon", "run", "--dir", directory.to_str().unwrap()])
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

/// Started by a shell whose umask lets everyone in, so only the daemon's own umask can keep what
/// it creates private: its store, socket and lock are owner-only.
#[test]
fn what_it_creates_is_owner_only_whatever_the_umask_it_inherits() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let plain = world
        .person()
        .command(&["daemon", "run", "--dir", directory.to_str().unwrap()]);
    let mut command = std::process::Command::new("/bin/sh");
    command
        .args(["-c", "umask 000; exec \"$0\" \"$@\""])
        .arg(plain.get_program())
        .args(plain.get_args())
        .env_clear()
        .envs(plain.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .current_dir(plain.get_current_dir().unwrap());
    let daemon = DaemonProcess::spawn(command);
    world.person().run(&["agents"]).ok();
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
