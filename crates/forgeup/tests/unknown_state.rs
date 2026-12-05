//! A failed state lookup proves nothing (coding standard SAFE-2): every command that refuses a
//! live daemon also refuses when it can't tell, names the failure, and changes nothing.
mod support;

use support::world::{World, snapshot};

const OLD: &str = "0.1.0+0123456789ab";
const NEW: &str = "0.2.0+0123456789ab";

/// A World with two builds of the fixture, `NEW` pinned after `OLD` in `default` and in Profile
/// `lab`, each with a data directory.
fn pinned() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.1.0", false));
    world.install(&world.tool("new", "fixture", "0.2.0", false));
    for args in [
        &["profile", "create", "lab"][..],
        &["pin", "fixture", OLD],
        &["pin", "fixture", NEW],
        &["pin", "fixture", OLD, "--profile", "lab"],
        &["pin", "fixture", NEW, "--profile", "lab"],
    ] {
        let out = world.forgeup(args);
        assert_eq!(out.code, 0, "{args:?}: {out:?}");
    }
    for profile in ["default", "lab"] {
        let data = world
            .forge_home
            .join("profiles")
            .join(profile)
            .join("fixture");
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("store"), "3").unwrap();
    }
    world
}

/// Runs `args` in `world` after `fail` set its seam up to fail, asserting a refusal with
/// `stderr` that changes nothing in the Forge Home.
fn refuses(world: &World, fail: fn(&World), args: &[&str], stderr: &str) {
    fail(world);
    let before = snapshot(&world.forge_home);

    let out = world.forgeup(args);

    assert_eq!(out.code, 1, "{args:?}: {out:?}");
    assert_eq!(out.stderr, stderr, "{args:?}");
    assert_eq!(snapshot(&world.forge_home), before, "{args:?}");
}

fn state_fails(world: &World) {
    world.fake.fail_state("no answer from systemd");
}

#[test]
fn unpin_refuses_when_the_state_lookup_fails() {
    refuses(
        &pinned(),
        state_fails,
        &["unpin", "fixture", "--profile", "lab"],
        "forgeup: could not tell whether forge-fixture in lab runs: no answer from systemd\n",
    );
}

fn instances_fail(world: &World) {
    world.fake.fail_instances("no answer from systemd");
}

#[test]
fn a_clone_refuses_when_the_source_profiles_instances_are_unknown() {
    refuses(
        &pinned(),
        instances_fail,
        &["profile", "create", "copy", "--from", "lab"],
        "forgeup: could not tell whether Profile lab runs: no answer from systemd\n",
    );
}

#[test]
fn profile_delete_refuses_when_the_profiles_instances_are_unknown() {
    refuses(
        &pinned(),
        instances_fail,
        &["profile", "delete", "lab"],
        "forgeup: could not tell whether Profile lab runs: no answer from systemd\n",
    );
}

#[test]
fn removing_the_last_build_refuses_when_the_instances_are_unknown() {
    let world = World::new();
    world.install(&world.tool("a", "fixture", "0.1.0", false));
    refuses(
        &world,
        instances_fail,
        &["remove", "fixture", OLD],
        "forgeup: could not tell whether forge-fixture is enabled anywhere: \
         no answer from systemd\n",
    );
}

#[test]
fn rollback_refuses_when_the_state_lookup_fails() {
    refuses(
        &pinned(),
        state_fails,
        &["rollback", "fixture", "--profile", "lab"],
        "forgeup: could not read the state of forge-fixture in lab: no answer from systemd\n",
    );
}

#[test]
fn start_stop_and_restart_of_one_tool_refuse_when_the_state_lookup_fails() {
    let world = pinned();
    for verb in ["start", "stop", "restart"] {
        refuses(
            &world,
            state_fails,
            &[verb, "fixture", "--profile", "lab"],
            "forgeup: could not read the state of forge-fixture in lab: no answer from systemd\n",
        );
    }
    assert_eq!(
        world
            .fake
            .calls()
            .iter()
            .filter(|call| !matches!(call, forgeup::service::fake::Call::InstallTool(_)))
            .count(),
        0,
        "{:?}",
        world.fake.calls()
    );
}

#[test]
fn start_stop_and_restart_of_a_whole_profile_refuse_each_tool_when_the_state_lookup_fails() {
    let world = pinned();
    for verb in ["start", "stop", "restart"] {
        refuses(
            &world,
            state_fails,
            &[verb, "--profile", "lab"],
            &format!(
                "forgeup: could not read the state of forge-fixture in lab: no answer from systemd\n\
                 forgeup: 1 of 1 Tools in lab failed to {verb}\n"
            ),
        );
    }
}
