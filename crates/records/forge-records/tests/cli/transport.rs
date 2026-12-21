//! The daemon's directory, its socket and its lock, and how every command finds them.
use crate::{
    contract::exchange,
    support::{DaemonProcess, World, arg, build},
};
use forge_records_server::{Daemon, DaemonConfig};
use serde_json::json;
use std::{
    fs::{self, File, Permissions},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
};

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn the_daemon_makes_its_directory_0700_and_only_the_owner_can_reach_the_socket() {
    let world = World::new();
    assert_eq!(mode(&world.daemon_directory()), 0o700);
    assert_eq!(mode(&world.socket()), 0o600);
    assert!(world.daemon_directory().join("records.lock").exists());
    assert!(world.database().exists());
}

#[test]
fn a_directory_others_can_enter_is_refused_and_left_alone() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, Permissions::from_mode(0o755)).unwrap();
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", arg(&directory)]);
    ran.refused(1, "refused");
    assert_eq!(mode(&directory), 0o755);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
}

#[test]
fn a_second_daemon_is_refused_and_the_first_goes_on() {
    let world = World::new();
    let directory = world.daemon_directory();
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", arg(&directory)]);
    assert_eq!(
        ran.refused(1, "refused"),
        "a daemon already runs in this directory.\n"
    );
    world.person().run(&["project", "list"]).ok();
}

/// A daemon directory, in the World's root, whose socket path is this many bytes long.
fn directory_with_socket_of(world: &World, bytes: usize) -> PathBuf {
    let fixed = world.root().as_os_str().len() + "/".len() + "/records.sock".len();
    let directory = world.root().join("d".repeat(bytes - fixed));
    assert_eq!(directory.join("records.sock").as_os_str().len(), bytes);
    directory
}

#[test]
fn a_socket_path_over_107_bytes_is_refused_before_anything_is_made() {
    let world = World::without_daemon();
    let directory = directory_with_socket_of(&world, 108);
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", arg(&directory)]);
    let refused = ran.refused(1, "refused");
    assert!(
        refused.starts_with("the socket's path would be 108 bytes long"),
        "{refused}"
    );
    assert!(refused.contains("107"), "{refused}");
    assert!(!directory.exists());
}

#[test]
fn a_socket_path_of_107_bytes_is_bound_whole() {
    let world = World::without_daemon();
    let directory = directory_with_socket_of(&world, 107);
    let daemon = DaemonProcess::start(&world.person(), &["--dir", arg(&directory)]);
    let socket = directory.join("records.sock");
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
    world.start();
    world.person().run(&["project", "list"]).ok();
}

#[test]
fn a_stopped_daemon_leaves_no_socket_and_keeps_its_records() {
    let mut world = World::new();
    let person = world.person();
    person.json(&["project", "add", "factory"]);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`.
    let task = person.json(&[
        "record",
        "open",
        "--type",
        "task",
        "--body",
        "Kept",
        "--no-projects",
    ]);
    world.stop();
    assert!(!world.socket().exists());
    world.start();
    let shown = person.json(&["record", "show", &task["id"].to_string()]);
    assert_eq!(shown["body"], "Kept");
}

/// Directory selection, as the daemon and every command share it.
#[test]
fn the_default_directory_is_in_the_home_directory_whatever_the_environment() {
    let world = World::without_daemon();
    let elsewhere = World::new();
    for unset in [None, Some("")] {
        let mut person = world
            .person()
            .without_env("FORGE_RECORDS_DIR")
            .env("XDG_DATA_HOME", world.root().join("xdg"));
        if let Some(empty) = unset {
            person = person.env("FORGE_RECORDS_DIR", empty);
        }
        let daemon = DaemonProcess::start(&person, &[]);
        let directory = world.root().join(".local/share/forge-records");
        assert_eq!(mode(&directory), 0o700);
        assert!(directory.join("records.sock").exists());
        assert!(directory.join("records.sqlite3").exists());
        assert!(!world.root().join("xdg").exists());
        // A client finds it the same way.
        if unset.is_none() {
            person.json(&["project", "add", "factory"]);
        }
        let listed = person.json(&["project", "list"]);
        assert_eq!(listed["projects"][0]["id"], "factory");
        daemon.terminate().failed(0);
    }
    let elsewhere = elsewhere.person().json(&["project", "list"]);
    assert_eq!(elsewhere, json!({"projects": []}));
}

#[test]
fn forge_records_dir_chooses_the_directory_of_every_command_and_the_daemon() {
    let world = World::without_daemon();
    let chosen = world.root().join("chosen");
    let person = world.person().env("FORGE_RECORDS_DIR", &chosen);
    let _daemon = DaemonProcess::start(&person, &[]);
    assert_eq!(mode(&chosen), 0o700);
    assert!(chosen.join("records.sock").exists());
    assert!(!world.root().join(".local/share/forge-records").exists());
    person.json(&["project", "add", "factory"]);
    // A relative one is taken from the current directory, as any path is.
    let relative = world
        .person()
        .env("FORGE_RECORDS_DIR", "../chosen")
        .json(&["project", "list"]);
    assert_eq!(relative["projects"][0]["id"], "factory");
}

#[test]
fn without_forge_records_dir_or_home_nothing_says_where_the_daemon_is() {
    let world = World::new();
    for unset in [None, Some("")] {
        let mut nobody = world
            .person()
            .without_env("HOME")
            .without_env("FORGE_RECORDS_DIR");
        if let Some(empty) = unset {
            nobody = nobody.env("FORGE_RECORDS_DIR", empty);
        }
        let failed = nobody
            .run(&["project", "list"])
            .refused(6, "daemon-unavailable");
        assert!(failed.contains("FORGE_RECORDS_DIR"), "{failed}");
        let refused = nobody.run(&["daemon", "run"]).refused(1, "refused");
        assert!(refused.contains("FORGE_RECORDS_DIR"), "{refused}");
    }
}

/// Starts a daemon in this process that must not start, and says why.
fn refused_start(world: &World) -> String {
    Daemon::start(DaemonConfig {
        directory: world.daemon_directory(),
        build: build(),
    })
    .err()
    .expect("a refusal")
    .message
}

/// The old daemon opened its store after binding its port; this one migrates first.
#[test]
fn the_lock_comes_before_the_database_and_the_database_before_the_socket() {
    let mut world = World::new();
    world.stop();
    fs::write(world.database(), "not a database").unwrap();
    // Each step would refuse, so the refusal shows which came first.
    fs::write(world.socket(), "not a socket").unwrap();

    let lock = File::open(world.daemon_directory().join("records.lock")).unwrap();
    lock.lock().unwrap();
    let refused = refused_start(&world);
    assert!(refused.contains("already runs"), "{refused}");
    lock.unlock().unwrap();

    let refused = refused_start(&world);
    assert!(refused.contains("not a database"), "{refused}");
    fs::remove_file(world.database()).unwrap();

    let refused = refused_start(&world);
    assert!(refused.contains("not a socket"), "{refused}");
    // A refused store never got a socket.
    assert!(
        !fs::symlink_metadata(world.socket())
            .unwrap()
            .file_type()
            .is_socket()
    );
}

#[test]
fn a_refused_store_is_not_served() {
    let mut world = World::new();
    world.stop();
    fs::write(world.database(), "not a database").unwrap();
    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", arg(&world.daemon_directory())]);
    assert_ne!(ran.code, 0, "{ran:?}");
    assert!(!world.socket().exists());
}

#[test]
fn former_dashboard_and_subscription_paths_answer_like_any_unknown_path() {
    let world = World::new();
    let answer = |path: &str| {
        let answer = exchange(
            &world.socket(),
            &format!("GET {path}"),
            // Changed by "How do existing Records and skills move to default@1?" (issue 09): Record payloads
            // changed shape, so the protocol is 3.
            "x-records-protocol: 3\r\n",
            "",
        );
        answer.lines().next().unwrap().to_owned()
    };
    let unknown = answer("/no-such-path");
    assert_eq!(unknown, "HTTP/1.1 404 Not Found");
    for path in [
        "/",
        "/records",
        "/records/1",
        "/assets/htmx.min.js",
        "/v1/agent-assignments/removed/record-update-subscriptions/1/events",
    ] {
        assert_eq!(answer(path), unknown, "{path}");
    }
    for method in [
        "agentSubscription_create",
        "agentSubscription_renew",
        "agentSubscription_delete",
        "system_status",
    ] {
        let jsonrpsee::core::client::Error::Call(error) = world.rpc(method, json!({})) else {
            panic!("{method}");
        };
        assert_eq!(error.code(), -32601, "{method}");
    }
}
