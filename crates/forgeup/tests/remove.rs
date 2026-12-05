//! `forgeup remove`: pinned refusal, `.previous` cleanup, and removing a Tool's last build.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, LeftAlone, UnitState, fake::Call},
};
use std::{fs, io::Write};
use support::world::World;

const OLD: &str = "0.3.0+0123456789ab";
const NEW: &str = "0.4.0+0123456789ab";

/// A World with the fixture Tool's `0.3.0` and `0.4.0` builds installed.
fn two_builds() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    world
}

/// Runs forgeup, asserting success.
fn ok(world: &World, args: &[&str]) {
    let out = world.forgeup(args);
    assert_eq!(out.code, 0, "{args:?}: {out:?}");
}

#[test]
fn a_pinned_key_is_refused_naming_every_profile_that_pins_it() {
    let world = two_builds();
    for profile in ["beta", "alpha", "gamma"] {
        ok(&world, &["profile", "create", profile]);
    }
    ok(&world, &["pin", "fixture", OLD]);
    ok(&world, &["pin", "fixture", OLD, "--profile", "beta"]);
    ok(&world, &["pin", "fixture", OLD, "--profile", "alpha"]);
    ok(&world, &["pin", "fixture", NEW, "--profile", "gamma"]);

    let out = world.forgeup(&["remove", "fixture", "0.3"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: forge-fixture {OLD} is pinned in alpha, beta, default; \
             pin another build there first\n"
        )
    );
    assert!(world.forge_home.join("tools/fixture").join(OLD).is_dir());
    assert!(
        !world
            .fake
            .calls()
            .contains(&Call::RemoveTool("fixture".into()))
    );
}

#[test]
fn removing_a_key_held_as_previous_deletes_those_links_and_names_the_profiles() {
    let world = two_builds();
    for profile in ["alpha", "gamma"] {
        ok(&world, &["profile", "create", profile]);
    }
    for profile in ["default", "alpha"] {
        ok(&world, &["pin", "fixture", OLD, "--profile", profile]);
        ok(&world, &["pin", "fixture", NEW, "--profile", profile]);
    }
    ok(&world, &["pin", "fixture", NEW, "--profile", "gamma"]);

    let out = world.forgeup(&["remove", "fixture", OLD]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!(
            "removed forge-fixture {OLD}\n\
             alpha, default lost Rollback of forge-fixture\n"
        )
    );
    let profiles = world.forge_home.join("profiles");
    for profile in ["default", "alpha", "gamma"] {
        let previous = profiles.join(profile).join("forge-fixture.previous");
        assert!(fs::symlink_metadata(&previous).is_err(), "{profile}");
        assert!(
            profiles.join(profile).join("forge-fixture").exists(),
            "{profile}"
        );
    }
    assert!(!world.forge_home.join("tools/fixture").join(OLD).exists());
    assert!(world.forge_home.join("tools/fixture").join(NEW).is_dir());
    assert!(
        !world
            .fake
            .calls()
            .contains(&Call::RemoveTool("fixture".into()))
    );
}

#[test]
fn removing_a_key_no_profile_refers_to_reports_no_lost_rollback() {
    let world = two_builds();
    ok(&world, &["pin", "fixture", NEW]);

    let out = world.forgeup(&["remove", "fixture", "0.3"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, format!("removed forge-fixture {OLD}\n"));
    assert!(!world.forge_home.join("tools/fixture").join(OLD).exists());
}

/// A World with one fixture build, `OLD`, installed and no Profile pinning it.
fn one_build() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world
}

fn set_state(world: &World, tool: &str, profile: &str, state: UnitState, enabled: bool) {
    world.fake.set_state(
        &ToolName::new(tool).unwrap(),
        &ProfileName::new(profile).unwrap(),
        InstanceState { state, enabled },
    );
}

#[test]
fn removing_the_last_build_while_enabled_in_one_profile_names_its_stop_command() {
    let world = one_build();
    set_state(&world, "fixture", "beta", UnitState::Stopped, true);

    let out = world.forgeup(&["remove", "fixture", OLD]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: can't remove the last build of forge-fixture: \
         forge-fixture is enabled in Profile beta; \
         stop it first: forgeup stop fixture --profile beta\n"
    );
    assert!(world.forge_home.join("tools/fixture").join(OLD).is_dir());
}

#[test]
fn removing_the_last_build_while_instances_are_enabled_is_refused_naming_them() {
    let world = one_build();
    world.install(&world.tool("other", "other", "1.0.0", false));
    set_state(&world, "fixture", "default", UnitState::Stopped, true);
    set_state(&world, "fixture", "beta", UnitState::Running, true);
    set_state(
        &world,
        "fixture",
        "gamma",
        UnitState::Failed { exit: 8 },
        false,
    );
    set_state(&world, "other", "default", UnitState::Running, true);

    let out = world.forgeup(&["remove", "fixture", OLD]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: can't remove the last build of forge-fixture: \
         forge-fixture is enabled in Profiles beta and default; \
         stop it first: forgeup stop fixture --profile <p>\n"
    );
    assert!(world.forge_home.join("tools/fixture").join(OLD).is_dir());
    assert!(
        !world
            .fake
            .calls()
            .contains(&Call::RemoveTool("fixture".into()))
    );
}

#[test]
fn removing_the_last_build_removes_the_shim_template_and_tool_directory() {
    let world = two_builds();
    ok(&world, &["pin", "fixture", OLD]);
    ok(&world, &["pin", "fixture", NEW]);
    ok(&world, &["remove", "fixture", OLD]);
    ok(&world, &["profile", "create", "alpha"]);
    ok(&world, &["pin", "fixture", NEW, "--profile", "alpha"]);
    ok(&world, &["pin", "fixture", NEW]);
    // Unpinning is out of scope: point both pins away by hand, as an operator might.
    for profile in ["default", "alpha"] {
        fs::remove_file(
            world
                .forge_home
                .join("profiles")
                .join(profile)
                .join("forge-fixture"),
        )
        .unwrap();
    }
    set_state(
        &world,
        "fixture",
        "alpha",
        UnitState::Failed { exit: 1 },
        false,
    );

    let out = world.forgeup(&["remove", "fixture", "0.4"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!(
            "removed forge-fixture {NEW}\n\
             removed forge-fixture's shim and service template: no build of it is left\n"
        )
    );
    assert!(!world.forge_home.join("tools/fixture").exists());
    assert_eq!(
        world.fake.calls().last(),
        Some(&Call::RemoveTool("fixture".into()))
    );
}

#[test]
fn a_foreign_unit_refusal_from_the_service_manager_is_reported_and_nothing_is_removed() {
    let world = one_build();
    world.fake.owned_by_other_home(
        &ToolName::new("fixture").unwrap(),
        "/elsewhere/forge".into(),
    );

    let out = world.forgeup(&["remove", "fixture", OLD]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture@.service belongs to Forge Home /elsewhere/forge; leaving it alone\n"
    );
    assert!(world.forge_home.join("tools/fixture").join(OLD).is_dir());
}

#[test]
fn a_foreign_file_the_service_manager_left_alone_is_warned_about() {
    let world = one_build();
    world.fake.leave_alone(LeftAlone::Foreign {
        path: "/units/forge-fixture@.service".into(),
    });

    let out = world.forgeup(&["remove", "fixture", OLD]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: warning: /units/forge-fixture@.service was not written by forgeup; left it alone\n"
    );
    assert!(!world.forge_home.join("tools/fixture").exists());
}

#[test]
fn key_resolution_refuses_as_pin_does() {
    let world = two_builds();
    world.install(&world.tool("third", "fixture", "1.0.0", false));
    let cases = [
        (
            "fixture",
            "0.",
            format!(
                "forgeup: \"0.\" matches several builds of forge-fixture: {OLD}, {NEW}; \
                 give more of the key\n"
            ),
        ),
        (
            "fixture",
            "2",
            format!(
                "forgeup: no build of forge-fixture matches \"2\"; installed: \
                 {OLD}, {NEW}, 1.0.0+0123456789ab\n"
            ),
        ),
        (
            "other",
            "1",
            "forgeup: no build of forge-other is installed; run: forgeup install <path>\n"
                .to_owned(),
        ),
    ];
    for (tool, key, message) in cases {
        let removed = world.forgeup(&["remove", tool, key]);
        let pinned = world.forgeup(&["pin", tool, key]);

        assert_eq!(removed.code, 1, "{removed:?}");
        assert_eq!(removed.stderr, message);
        assert_eq!(pinned.stderr, message);
    }
    assert_eq!(
        fs::read_dir(world.forge_home.join("tools/fixture"))
            .unwrap()
            .count(),
        3
    );
}

#[test]
fn remove_fails_at_once_while_another_forgeup_holds_the_lock() {
    let world = one_build();
    let mut held = fs::File::create(world.forge_home.join("forgeup.lock")).unwrap();
    held.lock().unwrap();
    writeln!(held, "4242").unwrap();

    let out = world.forgeup(&["remove", "fixture", OLD]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: another forgeup is running (pid 4242)\n"
    );
    assert!(world.forge_home.join("tools/fixture").join(OLD).is_dir());
    assert_eq!(world.fake.calls(), [Call::InstallTool("fixture".into())]);
}
