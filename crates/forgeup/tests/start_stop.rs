//! `forgeup start`/`stop`/`restart` against the in-memory fake: idempotence, refusals,
//! whole-Profile runs and exit codes.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, UnitState, fake::Call},
};
use std::{fs, io::Write, time::Duration};
use support::world::World;

const KEY: &str = "0.1.0+0123456789ab";

/// A World with each Tool of `tools` installed and pinned in the Default Profile.
fn pinned(tools: &[&str]) -> World {
    let mut world = World::new();
    world.timing.readiness_deadline = Duration::from_millis(100);
    world.timing.poll_interval = Duration::from_millis(10);
    for tool in tools {
        world.install(&world.tool(tool, tool, "0.1.0", false));
        let out = world.forgeup(&["pin", tool, KEY]);
        assert_eq!(out.code, 0, "{out:?}");
    }
    world
}

fn set(world: &World, tool: &str, profile: &str, state: UnitState, enabled: bool) {
    world.fake.set_state(
        &ToolName::new(tool).unwrap(),
        &ProfileName::new(profile).unwrap(),
        InstanceState { state, enabled },
    );
}

/// The lifecycle calls the fake received, without install's.
fn lifecycle_calls(world: &World) -> Vec<Call> {
    world
        .fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::Start(..) | Call::Stop(..) | Call::Restart(..)))
        .collect()
}

fn call(make: fn(String, String) -> Call, tool: &str) -> Call {
    make(tool.to_owned(), "default".to_owned())
}

#[test]
fn starting_a_running_tool_says_so_and_changes_nothing() {
    let world = pinned(&["alpha"]);
    set(&world, "alpha", "default", UnitState::Running, true);

    let out = world.forgeup(&["start", "alpha"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "forge-alpha in default is already running\n");
    assert_eq!(out.stderr, "");
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn stopping_a_stopped_tool_says_so_and_changes_nothing() {
    let world = pinned(&["alpha"]);

    let out = world.forgeup(&["stop", "alpha"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "forge-alpha in default is already stopped\n");
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn stopping_a_failed_tool_disables_it() {
    let world = pinned(&["alpha"]);
    set(
        &world,
        "alpha",
        "default",
        UnitState::Failed { exit: 8 },
        true,
    );

    let out = world.forgeup(&["stop", "alpha"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "stopped forge-alpha in default\n");
    assert_eq!(lifecycle_calls(&world), [call(Call::Stop, "alpha")]);
}

#[test]
fn restarting_a_tool_that_is_not_running_fails_and_suggests_start() {
    let world = pinned(&["alpha"]);
    set(
        &world,
        "alpha",
        "default",
        UnitState::Failed { exit: 1 },
        true,
    );

    let out = world.forgeup(&["restart", "alpha"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-alpha in default is not running; use `forgeup start alpha`\n"
    );
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn starting_a_tool_the_profile_does_not_pin_names_the_pin_command_and_pins_nothing() {
    let world = pinned(&["alpha"]);
    world.install(&world.tool("beta", "beta", "0.1.0", false));
    fs::create_dir_all(world.forge_home.join("profiles/work")).unwrap();

    let out = world.forgeup(&["start", "beta"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-beta is not pinned in default; run: forgeup pin beta <key>\n"
    );

    let out = world.forgeup(&["start", "alpha", "--profile", "work"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-alpha is not pinned in work; run: forgeup pin alpha <key> --profile work\n"
    );
    assert_eq!(lifecycle_calls(&world), []);
    assert!(
        fs::symlink_metadata(world.forge_home.join("profiles/default/forge-beta")).is_err(),
        "never pins on its own"
    );
}

#[test]
fn a_profile_that_does_not_exist_is_refused() {
    let world = pinned(&["alpha"]);

    let out = world.forgeup(&["stop", "--profile", "work"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: Profile work does not exist; run: forgeup profile create work\n"
    );
}

#[test]
fn a_profile_without_tools_has_nothing_to_do() {
    let world = World::new();

    for (command, line) in [
        ("start", "nothing to start\n"),
        ("stop", "nothing to stop\n"),
        ("restart", "nothing to restart\n"),
    ] {
        let out = world.forgeup(&[command]);

        assert_eq!(out.code, 0, "{out:?}");
        assert_eq!(out.stdout, line);
    }
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn a_whole_profile_goes_through_its_tools_in_name_order_and_carries_on_past_a_failure() {
    let world = pinned(&["gamma", "alpha", "beta"]);
    for tool in ["alpha", "beta", "gamma"] {
        set(&world, tool, "default", UnitState::Running, true);
    }
    world
        .fake
        .owned_by_other_home(&ToolName::new("beta").unwrap(), "/elsewhere".into());

    let out = world.forgeup(&["stop"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stdout,
        "stopped forge-alpha in default\nstopped forge-gamma in default\n"
    );
    assert_eq!(
        out.stderr,
        "forgeup: could not stop forge-beta in default: forge-beta@default.service belongs to \
         Forge Home /elsewhere; leaving it alone\n\
         forgeup: 1 of 3 Tools in default failed to stop\n"
    );
    assert_eq!(
        lifecycle_calls(&world),
        [
            call(Call::Stop, "alpha"),
            call(Call::Stop, "beta"),
            call(Call::Stop, "gamma"),
        ]
    );
}

#[test]
fn a_whole_profile_start_prints_one_line_per_tool_and_succeeds_when_none_failed() {
    let world = pinned(&["beta", "alpha"]);
    for tool in ["alpha", "beta"] {
        set(&world, tool, "default", UnitState::Running, true);
    }

    let out = world.forgeup(&["start"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        "forge-alpha in default is already running\nforge-beta in default is already running\n"
    );
}

#[test]
fn a_whole_profile_restart_fails_for_each_tool_that_is_not_running() {
    let world = pinned(&["alpha", "beta"]);

    let out = world.forgeup(&["restart"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-alpha in default is not running; use `forgeup start alpha`\n\
         forgeup: forge-beta in default is not running; use `forgeup start beta`\n\
         forgeup: 2 of 2 Tools in default failed to restart\n"
    );
}

#[test]
fn a_start_that_never_answers_is_still_starting_at_the_deadline() {
    let world = pinned(&["alpha"]);

    let out = world.forgeup(&["start", "alpha"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-alpha in default is still starting, see `forgeup logs alpha`\n"
    );
    assert_eq!(lifecycle_calls(&world), [call(Call::Start, "alpha")]);
}

#[test]
fn start_stop_and_restart_hold_the_lock() {
    let world = pinned(&["alpha"]);
    set(&world, "alpha", "default", UnitState::Running, true);
    let mut held = fs::File::create(world.forge_home.join("forgeup.lock")).unwrap();
    held.lock().unwrap();
    writeln!(held, "4242").unwrap();

    for command in ["start", "stop", "restart"] {
        let out = world.forgeup(&[command, "alpha"]);

        assert_eq!(out.code, 1, "{out:?}");
        assert_eq!(
            out.stderr,
            "forgeup: another forgeup is running (pid 4242)\n"
        );
    }
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn without_systemd_start_stop_and_restart_say_to_run_the_daemon() {
    let world = pinned(&["alpha"]);
    world.fake.not_init();

    for verb in ["start", "stop", "restart"] {
        let out = world.forgeup(&[verb, "alpha"]);

        assert_eq!(out.code, 1, "{verb}: {out:?}");
        assert_eq!(out.stdout, "", "{verb}");
        assert_eq!(
            out.stderr,
            format!(
                "forgeup: could not {verb} forge-alpha in default: systemd is not running here; \
                 run `forge-alpha daemon run` yourself\n"
            ),
            "{verb}"
        );
    }
}

#[test]
fn an_unreadable_profile_is_an_error_not_a_missing_pin() {
    use std::os::unix::fs::PermissionsExt;
    let world = pinned(&["alpha"]);
    let dir = world.forge_home.join("profiles/default");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o400)).unwrap();

    let out = world.forgeup(&["start", "alpha"]);

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr.starts_with(&format!(
            "forgeup: could not read {}: ",
            dir.join("forge-alpha").display()
        )),
        "{out:?}"
    );
    assert_eq!(lifecycle_calls(&world), []);
}
