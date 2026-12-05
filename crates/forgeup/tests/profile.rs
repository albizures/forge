//! `forgeup profile`: create, clone (`--from`), delete and list.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, UnitState, fake::Call},
};
use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::Path,
};
use support::world::{self as stand_ins, World};

const OLD: &str = "0.3.0+0123456789ab";
const NEW: &str = "0.4.0+0123456789ab";

fn pinned_to(key: &str) -> String {
    format!("../../tools/fixture/{key}/forge-fixture")
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Profile `src` pinning the fixture's `NEW` with `OLD` as previous, and holding fixture data
/// of every kind, plus data of a Tool it doesn't pin.
fn source() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    assert_eq!(world.forgeup(&["profile", "create", "src"]).code, 0);
    assert_eq!(
        world
            .forgeup(&["pin", "fixture", OLD, "--profile", "src"])
            .code,
        0
    );
    assert_eq!(
        world
            .forgeup(&["pin", "fixture", NEW, "--profile", "src"])
            .code,
        0
    );
    let data = world.forge_home.join("profiles/src/fixture");
    fs::create_dir(&data).unwrap();
    set_mode(&data, 0o750);
    fs::write(data.join("store"), "3").unwrap();
    set_mode(&data.join("store"), 0o600);
    fs::write(data.join("hook"), "#!/bin/sh\n").unwrap();
    set_mode(&data.join("hook"), 0o755);
    std::os::unix::fs::symlink("store", data.join("current")).unwrap();
    fs::create_dir(data.join("backups")).unwrap();
    fs::write(data.join("backups/1"), "2").unwrap();
    set_mode(&data.join("backups/1"), 0o440);
    set_mode(&data.join("backups"), 0o500);
    drop(UnixListener::bind(data.join("fixture.sock")).unwrap());
    let other = world.forge_home.join("profiles/src/other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("left"), "data without a pin").unwrap();
    world
}

fn set_state(world: &World, tool: &str, profile: &str, state: UnitState, enabled: bool) {
    world.fake.set_state(
        &ToolName::new(tool).unwrap(),
        &ProfileName::new(profile).unwrap(),
        InstanceState { state, enabled },
    );
}

/// Lets the temp directory be removed after a test made read-only directories.
fn writable(world: &World, profile: &str) {
    set_mode(
        &world
            .forge_home
            .join("profiles")
            .join(profile)
            .join("fixture/backups"),
        0o700,
    );
}

#[test]
fn create_makes_an_empty_profile_directory() {
    let world = World::new();

    let out = world.forgeup(&["profile", "create", "work"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "created Profile work\n");
    let dir = world.forge_home.join("profiles/work");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    assert_eq!(stand_ins::mode(&dir), 0o700);
}

#[test]
fn create_takes_a_name_of_exactly_32_bytes_and_refuses_33() {
    let world = World::new();
    let longest = format!("p{}", "a".repeat(31));
    let too_long = format!("{longest}a");

    let ok = world.forgeup(&["profile", "create", &longest]);
    let refused = world.forgeup(&["profile", "create", &too_long]);

    assert_eq!(ok.code, 0, "{ok:?}");
    assert!(world.forge_home.join("profiles").join(&longest).is_dir());
    assert_eq!(refused.code, 1, "{refused:?}");
    assert_eq!(
        refused.stderr,
        format!(
            "forgeup: \"{too_long}\" is not a Profile name: a Profile name matches [a-z][a-z0-9-]* and is at most 32 bytes\n"
        )
    );
    assert!(!world.forge_home.join("profiles").join(&too_long).exists());
}

#[test]
fn create_refuses_names_outside_the_rule_and_writes_nothing() {
    for bad in ["Work", "1st", "a b", "a_b", "a.b", ""] {
        let world = World::new();

        let out = world.forgeup(&["profile", "create", bad]);

        assert_eq!(out.code, 1, "{bad:?}: {out:?}");
        assert!(
            out.stderr
                .starts_with(&format!("forgeup: {bad:?} is not a Profile name")),
            "{bad:?}: {}",
            out.stderr
        );
        assert!(!world.forge_home.exists(), "{bad:?}");
    }
}

#[test]
fn create_refuses_the_default_profile_by_name() {
    let world = World::new();

    let out = world.forgeup(&["profile", "create", "default"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: the Default Profile always exists; it can't be created by name\n"
    );
    assert!(!world.forge_home.join("profiles/default").exists());
}

#[test]
fn create_refuses_an_existing_profile_and_leaves_it_alone() {
    let world = World::new();
    assert_eq!(world.forgeup(&["profile", "create", "work"]).code, 0);
    std::fs::write(world.forge_home.join("profiles/work/note"), "kept").unwrap();

    let out = world.forgeup(&["profile", "create", "work"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(out.stderr, "forgeup: Profile work already exists\n");
    assert_eq!(
        std::fs::read_to_string(world.forge_home.join("profiles/work/note")).unwrap(),
        "kept"
    );
}

#[test]
fn create_refuses_a_name_whose_socket_path_is_over_the_limit() {
    // Pad the Forge Home so a 32-byte Profile's socket is 108 bytes and the Default's fits.
    let dir = World::new().dir().as_os_str().len();
    let world = World::new().with_forge_home(&"h".repeat(44 - dir));
    world.install(&world.tool("a", "fixture", "0.3.0", false));
    let long = "p".repeat(32);
    let socket = world
        .forge_home
        .join(format!("profiles/{long}/fixture/fixture.sock"));
    assert_eq!(socket.as_os_str().len(), 108);

    let out = world.forgeup(&["profile", "create", &long]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: the socket path {} is 108 bytes, over the limit of 107; \
             choose a shorter FORGE_HOME or Profile name\n",
            socket.display()
        )
    );
    assert!(!world.forge_home.join("profiles").join(&long).exists());
    let shorter = "p".repeat(31);
    assert_eq!(world.forgeup(&["profile", "create", &shorter]).code, 0);
}

#[test]
fn a_clone_copies_the_pins_and_data_with_their_modes_but_no_rollback_or_sockets() {
    let world = source();

    let out = world.forgeup(&["profile", "create", "lab", "--from", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "created Profile lab from src\n");
    let lab = world.forge_home.join("profiles/lab");
    assert_eq!(stand_ins::mode(&lab), 0o700);
    let mut names: Vec<String> = fs::read_dir(&lab)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["fixture", "forge-fixture", "other"]);
    assert_eq!(
        fs::read_link(lab.join("forge-fixture"))
            .unwrap()
            .to_str()
            .unwrap(),
        pinned_to(NEW)
    );
    let data = lab.join("fixture");
    assert_eq!(stand_ins::mode(&data), 0o750);
    assert_eq!(fs::read_to_string(data.join("store")).unwrap(), "3");
    assert_eq!(stand_ins::mode(&data.join("store")), 0o600);
    assert_eq!(stand_ins::mode(&data.join("hook")), 0o755);
    assert_eq!(
        fs::read_link(data.join("current"))
            .unwrap()
            .to_str()
            .unwrap(),
        "store"
    );
    assert_eq!(stand_ins::mode(&data.join("backups")), 0o500);
    assert_eq!(fs::read_to_string(data.join("backups/1")).unwrap(), "2");
    assert_eq!(stand_ins::mode(&data.join("backups/1")), 0o440);
    assert!(fs::symlink_metadata(data.join("fixture.sock")).is_err());
    assert_eq!(
        fs::read_to_string(lab.join("other/left")).unwrap(),
        "data without a pin"
    );
    writable(&world, "lab");
    // The source is untouched.
    assert!(
        world
            .forge_home
            .join("profiles/src/forge-fixture.previous")
            .exists()
    );
    assert!(
        world
            .forge_home
            .join("profiles/src/fixture/fixture.sock")
            .exists()
    );
}

#[test]
fn a_clone_refuses_while_the_source_runs_naming_the_tools_and_the_stop_command() {
    let world = source();
    set_state(&world, "fixture", "src", UnitState::Running, true);
    set_state(
        &world,
        "other",
        "src",
        UnitState::Restarting { count: 2 },
        true,
    );
    set_state(&world, "third", "src", UnitState::Failed { exit: 8 }, false);
    set_state(&world, "fourth", "lab", UnitState::Running, true);

    let out = world.forgeup(&["profile", "create", "lab", "--from", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture and forge-other are running in Profile src; \
         stop them first: forgeup stop --profile src\n"
    );
    assert!(!world.forge_home.join("profiles/lab").exists());
    assert!(
        world
            .fake
            .calls()
            .iter()
            .all(|call| matches!(call, Call::InstallTool(_))),
        "forgeup never stops them itself: {:?}",
        world.fake.calls()
    );
}

#[test]
fn a_clone_refusal_naming_one_running_tool_is_singular() {
    let world = source();
    set_state(&world, "fixture", "src", UnitState::Running, true);

    let out = world.forgeup(&["profile", "create", "lab", "--from", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture is running in Profile src; \
         stop it first: forgeup stop --profile src\n"
    );
}

#[test]
fn a_clone_refusal_naming_three_running_tools_lists_them() {
    let world = source();
    for tool in ["fixture", "other", "third"] {
        set_state(&world, tool, "src", UnitState::Running, true);
    }

    let out = world.forgeup(&["profile", "create", "lab", "--from", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture, forge-other and forge-third are running in Profile src; \
         stop them first: forgeup stop --profile src\n"
    );
}

#[test]
fn a_clone_of_a_stopped_or_failed_source_succeeds() {
    let world = source();
    set_state(&world, "fixture", "src", UnitState::Stopped, false);
    set_state(&world, "other", "src", UnitState::Failed { exit: 8 }, false);

    let out = world.forgeup(&["profile", "create", "lab", "--from", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 0, "{out:?}");
    writable(&world, "lab");
    assert!(world.forge_home.join("profiles/lab/forge-fixture").exists());
}

#[test]
fn a_clone_of_a_missing_profile_is_refused() {
    let world = World::new();

    let out = world.forgeup(&["profile", "create", "lab", "--from", "nope"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(out.stderr, "forgeup: Profile nope does not exist\n");
    assert!(!world.forge_home.join("profiles/lab").exists());
}

#[test]
fn delete_refuses_the_default_profile() {
    let world = World::new();
    world.install(&world.tool("a", "fixture", "0.3.0", false));
    assert_eq!(world.forgeup(&["pin", "fixture", OLD]).code, 0);

    let out = world.forgeup(&["profile", "delete", "default"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: the Default Profile can't be deleted\n"
    );
    assert!(
        world
            .forge_home
            .join("profiles/default/forge-fixture")
            .exists()
    );
}

#[test]
fn delete_refuses_a_missing_profile() {
    let world = World::new();

    let out = world.forgeup(&["profile", "delete", "nope"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(out.stderr, "forgeup: Profile nope does not exist\n");
}

#[test]
fn delete_refuses_a_profile_with_a_running_or_enabled_instance_naming_them() {
    let world = source();
    set_state(&world, "fixture", "src", UnitState::Stopped, true);
    set_state(
        &world,
        "other",
        "src",
        UnitState::Restarting { count: 1 },
        false,
    );
    set_state(&world, "third", "src", UnitState::Failed { exit: 8 }, false);

    let out = world.forgeup(&["profile", "delete", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-other is running and forge-fixture is enabled in Profile src; \
         stop them first: forgeup stop --profile src\n"
    );
    assert!(world.forge_home.join("profiles/src/fixture/store").exists());
    assert!(
        !world
            .fake
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Stop(..))),
        "{:?}",
        world.fake.calls()
    );
}

#[test]
fn a_delete_refusal_naming_one_tool_is_singular() {
    let world = source();
    set_state(&world, "fixture", "src", UnitState::Stopped, true);

    let out = world.forgeup(&["profile", "delete", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture is enabled in Profile src; \
         stop it first: forgeup stop --profile src\n"
    );
    assert!(world.forge_home.join("profiles/src").is_dir());
}

#[test]
fn a_delete_refusal_lists_several_running_and_enabled_tools() {
    let world = source();
    set_state(&world, "fixture", "src", UnitState::Running, true);
    set_state(&world, "other", "src", UnitState::Running, false);
    set_state(&world, "third", "src", UnitState::Stopped, true);
    set_state(&world, "fourth", "src", UnitState::Failed { exit: 1 }, true);

    let out = world.forgeup(&["profile", "delete", "src"]);

    writable(&world, "src");
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture and forge-other are running and \
         forge-fourth and forge-third are enabled in Profile src; \
         stop them first: forgeup stop --profile src\n"
    );
}

#[test]
fn delete_stops_a_leftover_failed_instance_then_removes_the_whole_profile() {
    let world = source();
    set_state(
        &world,
        "fixture",
        "src",
        UnitState::Failed { exit: 8 },
        false,
    );
    set_state(&world, "other", "src", UnitState::Stopped, false);

    let out = world.forgeup(&["profile", "delete", "src"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "deleted Profile src\n");
    assert!(fs::symlink_metadata(world.forge_home.join("profiles/src")).is_err());
    let stops: Vec<Call> = world
        .fake
        .calls()
        .into_iter()
        .filter(|call| !matches!(call, Call::InstallTool(_)))
        .collect();
    assert_eq!(stops, [Call::Stop("fixture".into(), "src".into())]);
    // Nothing is left behind under a temp name either.
    assert_eq!(
        fs::read_dir(world.forge_home.join("profiles"))
            .unwrap()
            .count(),
        0
    );
}

/// `default` pins the fixture's NEW and `other`, `lab` pins OLD, `work` is empty. Two of
/// `default`'s instances run; `lab`'s is only enabled.
fn three_profiles() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    world.install(&world.tool("other", "other", "1.0.0", false));
    for (tool, key, profile) in [
        ("fixture", NEW, "default"),
        ("other", "1.0.0", "default"),
        ("fixture", OLD, "lab"),
    ] {
        if profile != "default" && !world.forge_home.join("profiles").join(profile).exists() {
            assert_eq!(world.forgeup(&["profile", "create", profile]).code, 0);
        }
        let out = world.forgeup(&["pin", tool, key, "--profile", profile]);
        assert_eq!(out.code, 0, "{out:?}");
    }
    assert_eq!(world.forgeup(&["profile", "create", "work"]).code, 0);
    set_state(&world, "fixture", "default", UnitState::Running, true);
    set_state(
        &world,
        "other",
        "default",
        UnitState::Restarting { count: 1 },
        true,
    );
    set_state(&world, "fixture", "lab", UnitState::Stopped, true);
    world
}

#[test]
fn list_prints_a_row_per_profile_with_its_pins_and_running_count() {
    let world = three_profiles();

    let out = world.forgeup(&["profile", "list"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        "* default  fixture 0.4.0+0123456789ab, other 1.0.0+0123456789ab  2 running\n\
         \x20 lab  fixture 0.3.0+0123456789ab  0 running\n\
         \x20 work  no Tools  0 running\n"
    );
}

#[test]
fn list_shows_the_default_profile_before_its_directory_exists() {
    let world = World::new();

    let out = world.forgeup(&["profile", "list"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "* default  no Tools  0 running\n");
    assert!(!world.forge_home.exists(), "list writes nothing");
}

#[test]
fn list_json_gives_each_profile_its_tools_pins_running_count_and_selection() {
    let world = three_profiles();

    let out = world.forgeup(&["profile", "list", "--json"]);

    assert_eq!(out.code, 0, "{out:?}");
    let rows: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(
        rows,
        serde_json::json!([
            {
                "profile": "default",
                "selected": true,
                "tools": [
                    {"tool": "fixture", "pinned": NEW},
                    {"tool": "other", "pinned": "1.0.0+0123456789ab"},
                ],
                "running": 2,
            },
            {
                "profile": "lab",
                "selected": false,
                "tools": [{"tool": "fixture", "pinned": OLD}],
                "running": 0,
            },
            {"profile": "work", "selected": false, "tools": [], "running": 0},
        ])
    );
}

#[test]
fn the_selected_marker_follows_forge_profile_then_the_default() {
    let world = three_profiles();
    let selected = |environment: &forgeup::Environment, args: &[&str]| {
        let out = world.forgeup_in(environment, args);
        assert_eq!(out.code, 0, "{out:?}");
        let rows: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
        rows.as_array()
            .unwrap()
            .iter()
            .filter(|row| row["selected"] == true)
            .map(|row| row["profile"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let plain = world.environment();
    let lab = forgeup::Environment {
        forge_profile: Some("lab".into()),
        ..world.environment()
    };
    let empty = forgeup::Environment {
        forge_profile: Some("".into()),
        ..world.environment()
    };

    assert_eq!(
        selected(&plain, &["profile", "list", "--json"]),
        ["default"]
    );
    assert_eq!(
        selected(&empty, &["profile", "list", "--json"]),
        ["default"]
    );
    assert_eq!(selected(&lab, &["profile", "list", "--json"]), ["lab"]);
    assert_eq!(
        world
            .forgeup_in(&lab, &["profile", "list", "--profile", "work"])
            .code,
        2,
        "the marker follows FORGE_PROFILE or default; profile list takes no --profile"
    );
    let out = world.forgeup_in(&lab, &["profile", "list"]);
    assert!(out.stdout.contains("\n* lab  "), "{}", out.stdout);
}

#[test]
fn create_and_delete_hold_the_lock() {
    use std::io::Write;
    let world = World::new();
    assert_eq!(world.forgeup(&["profile", "create", "work"]).code, 0);
    let mut held = fs::File::create(world.forge_home.join("forgeup.lock")).unwrap();
    held.lock().unwrap();
    writeln!(held, "4242").unwrap();
    let refused = "forgeup: another forgeup is running (pid 4242)\n";

    for args in [
        &["profile", "create", "lab"][..],
        &["profile", "create", "lab", "--from", "work"],
        &["profile", "delete", "work"],
    ] {
        let out = world.forgeup(args);
        assert_eq!((out.code, out.stderr.as_str()), (1, refused), "{args:?}");
    }
    assert!(!world.forge_home.join("profiles/lab").exists());
    assert!(world.forge_home.join("profiles/work").is_dir());
    assert_eq!(
        world.forgeup(&["profile", "list"]).code,
        0,
        "list takes no lock"
    );
}

#[test]
fn a_crashed_clones_read_only_leftover_is_removed_by_the_next_mutating_run() {
    let world = World::new();
    let leftover = world.forge_home.join("profiles/.forgeup-tmp-1-0-lab");
    fs::create_dir_all(leftover.join("fixture/backups")).unwrap();
    fs::write(leftover.join("fixture/backups/1"), "2").unwrap();
    set_mode(&leftover.join("fixture/backups"), 0o500);

    let out = world.forgeup(&["profile", "create", "work"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(fs::symlink_metadata(&leftover).is_err());
}
