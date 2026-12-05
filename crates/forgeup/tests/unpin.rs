//! `forgeup unpin`: refusals while the instance runs, is enabled or isn't pinned, and what an
//! unpin leaves (the Tool's data, never its links).
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, UnitState},
};
use std::{fs, io::Write};
use support::world::World;

const OLD: &str = "0.3.0+0123456789ab";
const NEW: &str = "0.4.0+0123456789ab";

/// Runs forgeup, asserting success.
fn ok(world: &World, args: &[&str]) {
    let out = world.forgeup(args);
    assert_eq!(out.code, 0, "{args:?}: {out:?}");
}

/// A World pinning the fixture's `NEW` in `profile`, with `OLD` as its previous pin and a data
/// directory.
fn pinned(profile: &str) -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    if profile != "default" {
        ok(&world, &["profile", "create", profile]);
    }
    ok(&world, &["pin", "fixture", OLD, "--profile", profile]);
    ok(&world, &["pin", "fixture", NEW, "--profile", profile]);
    let data = world
        .forge_home
        .join("profiles")
        .join(profile)
        .join("fixture");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("store"), "3").unwrap();
    world
}

fn set_state(world: &World, profile: &str, state: UnitState, enabled: bool) {
    world.fake.set_state(
        &ToolName::new("fixture").unwrap(),
        &ProfileName::new(profile).unwrap(),
        InstanceState { state, enabled },
    );
}

fn exists(world: &World, path: &str) -> bool {
    fs::symlink_metadata(world.forge_home.join(path)).is_ok()
}

#[test]
fn unpin_deletes_the_pin_and_previous_links_and_keeps_the_data() {
    let world = pinned("default");

    let out = world.forgeup(&["unpin", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "unpinned forge-fixture in default\n");
    assert_eq!(out.stderr, "");
    assert!(!exists(&world, "profiles/default/forge-fixture"));
    assert!(!exists(&world, "profiles/default/forge-fixture.previous"));
    assert_eq!(
        fs::read_to_string(world.forge_home.join("profiles/default/fixture/store")).unwrap(),
        "3"
    );
    assert!(
        world
            .fake
            .calls()
            .iter()
            .all(|call| matches!(call, forgeup::service::fake::Call::InstallTool(_)))
    );
}

#[test]
fn a_tool_the_profile_does_not_pin_is_refused_with_the_pin_command() {
    let world = pinned("default");
    ok(&world, &["profile", "create", "lab"]);
    fs::create_dir(world.forge_home.join("profiles/lab/fixture")).unwrap();

    let out = world.forgeup(&["unpin", "fixture", "--profile", "lab"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture is not pinned in lab; run: forgeup pin fixture <key> --profile lab\n"
    );
    assert!(exists(&world, "profiles/lab/fixture"));
    assert!(exists(&world, "profiles/default/forge-fixture"));
}

#[test]
fn a_profile_that_does_not_exist_is_refused() {
    let world = pinned("default");

    let out = world.forgeup(&["unpin", "fixture", "--profile", "nope"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: Profile nope does not exist; run: forgeup profile create nope\n"
    );
    assert!(!exists(&world, "profiles/nope"));
}

#[test]
fn a_running_restarting_or_enabled_instance_is_refused_with_the_stop_command() {
    for (state, enabled, what) in [
        (UnitState::Running, true, "running"),
        (UnitState::Restarting { count: 2 }, false, "running"),
        (UnitState::Stopped, true, "enabled"),
        (UnitState::Failed { exit: 8 }, true, "enabled"),
    ] {
        let world = pinned("lab");
        set_state(&world, "lab", state, enabled);

        let out = world.forgeup(&["unpin", "fixture", "--profile", "lab"]);

        assert_eq!(out.code, 1, "{state:?}: {out:?}");
        assert_eq!(
            out.stderr,
            format!(
                "forgeup: forge-fixture is {what} in Profile lab; \
                 stop it first: forgeup stop fixture --profile lab\n"
            ),
            "{state:?}"
        );
        assert!(exists(&world, "profiles/lab/forge-fixture"));
        assert!(exists(&world, "profiles/lab/forge-fixture.previous"));
    }
}

#[test]
fn a_failed_instance_that_is_not_enabled_is_unpinned() {
    let world = pinned("default");
    set_state(&world, "default", UnitState::Failed { exit: 8 }, false);

    let out = world.forgeup(&["unpin", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(!exists(&world, "profiles/default/forge-fixture"));
}

#[test]
fn unpin_holds_the_lock() {
    let world = pinned("default");
    let mut held = fs::File::create(world.forge_home.join("forgeup.lock")).unwrap();
    held.lock().unwrap();
    writeln!(held, "4242").unwrap();

    let out = world.forgeup(&["unpin", "fixture"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: another forgeup is running (pid 4242)\n"
    );
    assert!(exists(&world, "profiles/default/forge-fixture"));
}

#[test]
fn after_unpin_status_shows_data_without_a_pin_and_remove_takes_the_last_build() {
    let world = pinned("default");
    ok(&world, &["unpin", "fixture"]);

    let status = world.forgeup(&["status", "fixture"]);
    assert_eq!(status.code, 0, "{status:?}");
    assert!(status.stdout.contains("data without a pin"), "{status:?}");

    ok(&world, &["remove", "fixture", OLD]);
    let out = world.forgeup(&["remove", "fixture", NEW]);
    assert_eq!(out.code, 0, "{out:?}");
    assert!(!exists(&world, "tools/fixture"));
}
