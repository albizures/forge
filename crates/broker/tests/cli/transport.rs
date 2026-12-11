//! The socket, the directory and the lock.
use crate::support::{DaemonProcess, World, short};
use forge_broker::{Daemon, DaemonConfig, Limits, Word};
use std::{
    fs::{self, Permissions},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    time::{Duration, Instant},
};

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn only_the_owner_can_reach_the_socket() {
    let world = World::new();
    assert_eq!(mode(&world.daemon_directory()), 0o700);
    assert_eq!(mode(&world.socket()), 0o600);
}

#[test]
fn a_directory_others_can_enter_is_refused_and_left_alone() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, Permissions::from_mode(0o755)).unwrap();
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);
    assert!(ran.failed(1).starts_with("refused: "));
    assert_eq!(mode(&directory), 0o755);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
}

#[test]
fn a_second_daemon_is_refused_and_the_first_goes_on() {
    let world = World::new();
    let directory = world.daemon_directory();
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);
    assert_eq!(
        ran.failed(1),
        "refused: a daemon already runs in this directory.\n"
    );
    world.person().run(&["participants"]).ok();
}

/// A daemon directory, in the World's root, whose socket path is this many bytes long.
fn directory_with_socket_of(world: &World, bytes: usize) -> std::path::PathBuf {
    let fixed = world.root().as_os_str().len() + "/".len() + "/broker.sock".len();
    let directory = world.root().join("d".repeat(bytes - fixed));
    assert_eq!(directory.join("broker.sock").as_os_str().len(), bytes);
    directory
}

#[test]
fn a_socket_path_over_107_bytes_is_refused_before_anything_is_made() {
    let world = World::without_daemon();
    let directory = directory_with_socket_of(&world, 108);
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);
    let refused = ran.failed(1);
    assert!(
        refused.starts_with("refused: the socket's path would be 108 bytes long"),
        "{refused}"
    );
    assert!(refused.contains("107"), "{refused}");
    assert!(!directory.exists());
}

#[test]
fn a_socket_path_of_107_bytes_is_bound_whole() {
    let world = World::without_daemon();
    let directory = directory_with_socket_of(&world, 107);
    let daemon = DaemonProcess::start(&world.person(), &["--dir", directory.to_str().unwrap()]);
    let socket = directory.join("broker.sock");
    assert!(
        fs::symlink_metadata(&socket)
            .unwrap()
            .file_type()
            .is_socket()
    );
    UnixStream::connect(&socket).unwrap();
    daemon.kill();
}

#[test]
fn a_stale_socket_is_replaced() {
    let mut world = World::without_daemon();
    world.daemon_process().kill();
    assert!(
        fs::symlink_metadata(world.socket())
            .unwrap()
            .file_type()
            .is_socket()
    );
    world.start(Limits::default());
    world.person().run(&["participants"]).ok();
}

#[test]
fn a_daemon_that_does_not_hold_the_lock_leaves_a_stale_socket() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    world.daemon_process().kill();
    let lock = fs::File::open(directory.join("broker.lock")).unwrap();
    lock.lock().unwrap();
    let refused = Daemon::start(DaemonConfig {
        directory,
        limits: Limits::default(),
        build: forge_broker::Build::current(),
    })
    .err()
    .unwrap();
    assert_eq!(refused.word, Word::Refused);
    assert!(world.socket().exists());
}

#[test]
fn something_else_in_the_sockets_place_is_not_removed() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, Permissions::from_mode(0o700)).unwrap();
    fs::write(world.socket(), "kept").unwrap();
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);
    assert!(ran.failed(1).contains("not a socket"));
    assert_eq!(fs::read_to_string(world.socket()).unwrap(), "kept");
}

#[test]
fn a_stopped_daemon_leaves_no_socket_and_another_can_start() {
    let mut world = World::new();
    world.stop();
    assert!(!world.socket().exists());
    world.start(Limits::default());
    world.person().run(&["participants"]).ok();
}

#[test]
fn the_default_directory_is_in_the_home_directory_whatever_the_environment() {
    let world = World::without_daemon();
    let elsewhere = World::new();
    for unset in [None, Some("")] {
        let mut person = world
            .person()
            .without_env("FORGE_BROKER_DIR")
            .env("XDG_DATA_HOME", world.root().join("xdg"))
            .env("BROKER_SOCKET", elsewhere.socket());
        if let Some(empty) = unset {
            person = person.env("FORGE_BROKER_DIR", empty);
        }
        let daemon = DaemonProcess::start(&person, &[]);
        let directory = world.root().join(".local/share/forge-broker");
        assert_eq!(mode(&directory), 0o700);
        assert!(directory.join("broker.sock").exists());
        assert!(!world.root().join("xdg").exists());
        // A client ignores XDG_DATA_HOME and BROKER_SOCKET as well.
        if unset.is_none() {
            let planner = person.clone().env("AI_AGENT", "claude-code_2-1-333_agent");
            let planner = planner.env("CLAUDE_CODE_SESSION_ID", "s1");
            planner.run(&["register", "--name", "planner"]).ok();
        }
        assert!(person.run(&["participants"]).ok().contains("planner"));
        daemon.terminate().failed(0);
    }
    assert!(
        !elsewhere
            .person()
            .run(&["participants"])
            .ok()
            .contains("planner")
    );
}

#[test]
fn forge_broker_dir_chooses_the_directory_of_every_command_and_the_daemon() {
    let world = World::without_daemon();
    let elsewhere = World::new();
    let chosen = world.root().join("chosen");
    let person = world
        .person()
        .env("FORGE_BROKER_DIR", &chosen)
        .env("BROKER_SOCKET", elsewhere.socket());
    let _daemon = DaemonProcess::start(&person, &[]);
    assert_eq!(mode(&chosen), 0o700);
    assert!(chosen.join("broker.sock").exists());
    assert!(!world.root().join(".local/share/forge-broker").exists());
    let planner = world
        .claude("s1")
        .env("FORGE_BROKER_DIR", &chosen)
        .env("BROKER_SOCKET", elsewhere.socket());
    planner.run(&["register", "--name", "planner"]).ok();
    assert!(person.run(&["participants"]).ok().contains("planner"));
    assert!(
        !elsewhere
            .person()
            .run(&["participants"])
            .ok()
            .contains("planner")
    );
    // A relative one is taken from the current directory, as any path is.
    let relative = world
        .claude("s1")
        .env("FORGE_BROKER_DIR", "../chosen")
        .run(&["participants"])
        .ok();
    assert!(relative.contains("planner"), "{relative}");
}

#[test]
fn without_forge_broker_dir_or_home_nothing_says_where_the_daemon_is() {
    let world = World::new();
    for unset in [None, Some("")] {
        let mut nobody = world
            .claude("s1")
            .without_env("HOME")
            .without_env("FORGE_BROKER_DIR")
            .env("BROKER_SOCKET", world.socket());
        if let Some(empty) = unset {
            nobody = nobody.env("FORGE_BROKER_DIR", empty);
        }
        let failed = nobody.run(&["participants"]).failed(6);
        assert!(failed.contains("FORGE_BROKER_DIR"), "{failed}");
        let refused = nobody.run(&["daemon", "run"]).failed(1);
        assert!(refused.contains("FORGE_BROKER_DIR"), "{refused}");
    }
}

#[test]
fn no_daemon_is_unavailable_after_5_seconds() {
    assert_eq!(Limits::default().unavailable, Duration::from_secs(5));
    let world = World::without_daemon();
    let started = Instant::now();
    assert_eq!(
        world
            .claude("s1")
            .run_with(short(), &["register", "--name", "planner"])
            .failed(6),
        "broker unavailable: no answer on ~/broker/broker.sock for 300ms.\n\
         next: tell your user. Do not start a daemon.\n"
    );
    assert!(started.elapsed() >= short().unavailable);
}

#[test]
fn a_daemon_that_starts_in_time_is_found() {
    let mut world = World::without_daemon();
    let caller = world.person();
    let command = std::thread::spawn(move || caller.run(&["participants"]));
    world.start(Limits::default());
    command.join().unwrap().ok();
}

#[test]
fn why_a_socket_cannot_be_used_is_told() {
    let world = World::without_daemon();
    let file = world.root().join("file");
    fs::write(&file, "").unwrap();
    let person = world.claude("s1").env("FORGE_BROKER_DIR", &file);
    let limits = Limits {
        silence: Duration::from_millis(300),
        ..short()
    };
    for args in [&["participants"][..], &["wait"]] {
        assert_eq!(
            person.run_with(limits, args).failed(6),
            "broker unavailable: no answer on ~/file/broker.sock for 300ms (Not a directory (os error 20)).\n\
             next: tell your user. Do not start a daemon.\n"
        );
    }
}

#[test]
fn a_daemon_that_never_answers_is_unavailable() {
    let world = World::without_daemon();
    let socket = world.side_socket("silent");
    let _silent = UnixListener::bind(&socket).unwrap();
    let failed = world
        .person()
        .through(&socket)
        .run_with(short(), &["participants"])
        .failed(6);
    // As long as its answer was waited for, and not only until it was reached.
    assert_eq!(
        failed,
        "broker unavailable: no answer on ~/silent/broker.sock for 600ms.\n\
         next: tell your user. Do not start a daemon.\n"
    );
}
