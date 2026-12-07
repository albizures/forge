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
fn it_logs_no_environment_value() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let person = world
        .person()
        .env("FORGE_RECORDS_LOG", "trace")
        .env("SECRET", "daemon-environment-value");
    let daemon = DaemonProcess::start(&person, &["--dir", arg(&directory)]);
    world
        .person()
        .env("SECRET", "client-environment-value")
        .run(&["workspace", "list"])
        .ok();
    let log = daemon.terminate().failed(0);
    for expected in [" started ", "stopped"] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }
    assert!(!log.contains("environment-value"), "{log}");
}

#[test]
fn the_level_is_set_by_forge_records_log() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let args = ["daemon", "run", "--dir", arg(&directory)];
    let refused = world
        .person()
        .env("FORGE_RECORDS_LOG", "secret-value")
        .run(&args)
        .refused(2, "usage");
    assert!(refused.starts_with("FORGE_RECORDS_LOG "), "{refused}");
    assert!(!refused.contains("secret-value"), "{refused}");

    // At `error` nothing is said, so the daemon is found by a command that waits for it.
    let mut quiet = world
        .person()
        .env("FORGE_RECORDS_LOG", "error")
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

/// The daemon listens on its socket only: a process of its own opens no TCP or UDP port.
#[cfg(target_os = "linux")]
#[test]
fn it_opens_no_network_listener() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let daemon = DaemonProcess::start(&world.person(), &["--dir", arg(&directory)]);
    let pid = daemon.pid();
    let sockets: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(|fd| std::fs::read_link(fd.unwrap().path()).ok())
        .filter_map(|target| {
            let target = target.to_string_lossy().into_owned();
            target
                .strip_prefix("socket:[")
                .and_then(|inode| inode.strip_suffix(']'))
                .map(str::to_owned)
        })
        .collect();
    assert!(!sockets.is_empty());
    for table in ["tcp", "tcp6", "udp", "udp6"] {
        let table = std::fs::read_to_string(format!("/proc/{pid}/net/{table}")).unwrap();
        for line in table.lines().skip(1) {
            let inode = line.split_whitespace().nth(9).unwrap();
            assert!(!sockets.iter().any(|socket| socket == inode), "{line}");
        }
    }
    daemon.terminate().failed(0);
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
        .command(&["daemon", "run", "--dir", arg(&directory)]);
    let mut command = std::process::Command::new("/bin/sh");
    command
        .args(["-c", "umask 000; exec \"$0\" \"$@\""])
        .arg(plain.get_program())
        .args(plain.get_args())
        .env_clear()
        .envs(plain.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .current_dir(plain.get_current_dir().unwrap());
    let daemon = DaemonProcess::spawn(command);
    world.person().run(&["workspace", "list"]).ok();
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
