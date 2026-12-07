//! The daemon's directory, its socket and its lock, and how every command finds them.
use crate::support::{DaemonProcess, World, arg};
use forge_workspaces::Limits;
use serde_json::json;
use std::{
    fs::{self, Permissions},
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
    assert!(world.daemon_directory().join("workspaces.lock").exists());
    assert!(world.daemon_directory().join("workspaces.sqlite3").exists());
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
    world.person().run(&["workspace", "list"]).ok();
}

/// A daemon directory, in the World's root, whose socket path is this many bytes long.
fn directory_with_socket_of(world: &World, bytes: usize) -> PathBuf {
    let fixed = world.root().as_os_str().len() + "/".len() + "/workspaces.sock".len();
    let directory = world.root().join("d".repeat(bytes - fixed));
    assert_eq!(directory.join("workspaces.sock").as_os_str().len(), bytes);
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
    let socket = directory.join("workspaces.sock");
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
    world.person().run(&["workspace", "list"]).ok();
}

#[test]
fn a_stopped_daemon_leaves_no_socket_and_keeps_its_workspaces() {
    let mut world = World::new();
    let root = world.new_root("factory");
    world
        .person()
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();
    world.stop();
    assert!(!world.socket().exists());
    world.start(Limits::default());
    let listed = world.person().json(&["workspace", "list"]);
    assert_eq!(listed["workspaces"][0]["id"], "factory");
}

#[test]
fn the_default_directory_is_in_the_home_directory_whatever_the_environment() {
    let world = World::without_daemon();
    let elsewhere = World::new();
    let root = world.new_root("factory");
    for unset in [None, Some("")] {
        let mut person = world
            .person()
            .without_env("FORGE_WORKSPACES_DIR")
            .env("XDG_DATA_HOME", world.root().join("xdg"));
        if let Some(empty) = unset {
            person = person.env("FORGE_WORKSPACES_DIR", empty);
        }
        let daemon = DaemonProcess::start(&person, &[]);
        let directory = world.root().join(".local/share/forge-workspaces");
        assert_eq!(mode(&directory), 0o700);
        assert!(directory.join("workspaces.sock").exists());
        assert!(!world.root().join("xdg").exists());
        // A client finds it the same way.
        if unset.is_none() {
            person
                .run(&["workspace", "add", "factory", arg(&root)])
                .ok();
        }
        let listed = person.json(&["workspace", "list"]);
        assert_eq!(listed["workspaces"][0]["id"], "factory");
        daemon.terminate().failed(0);
    }
    let elsewhere = elsewhere.person().json(&["workspace", "list"]);
    assert_eq!(elsewhere, json!({"workspaces": []}));
}

#[test]
fn forge_workspaces_dir_chooses_the_directory_of_every_command_and_the_daemon() {
    let world = World::without_daemon();
    let chosen = world.root().join("chosen");
    let person = world.person().env("FORGE_WORKSPACES_DIR", &chosen);
    let _daemon = DaemonProcess::start(&person, &[]);
    assert_eq!(mode(&chosen), 0o700);
    assert!(chosen.join("workspaces.sock").exists());
    assert!(!world.root().join(".local/share/forge-workspaces").exists());
    let root = world.new_root("factory");
    person
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();
    // A relative one is taken from the current directory, as any path is.
    let relative = world
        .person()
        .env("FORGE_WORKSPACES_DIR", "../chosen")
        .json(&["workspace", "list"]);
    assert_eq!(relative["workspaces"][0]["id"], "factory");
}

#[test]
fn without_forge_workspaces_dir_or_home_nothing_says_where_the_daemon_is() {
    let world = World::new();
    for unset in [None, Some("")] {
        let mut nobody = world
            .person()
            .without_env("HOME")
            .without_env("FORGE_WORKSPACES_DIR");
        if let Some(empty) = unset {
            nobody = nobody.env("FORGE_WORKSPACES_DIR", empty);
        }
        let failed = nobody
            .run(&["workspace", "list"])
            .refused(6, "daemon-unavailable");
        assert!(failed.contains("FORGE_WORKSPACES_DIR"), "{failed}");
        let refused = nobody.run(&["daemon", "run"]).refused(1, "refused");
        assert!(refused.contains("FORGE_WORKSPACES_DIR"), "{refused}");
    }
}
