//! `forgeup status` against the in-memory fake: rows and JSON for every state, and exit codes.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, UnitState},
};
use serde_json::{Value, json};
use std::{fs, io::Write};
use support::world::World;

const KEY: &str = "0.1.0+0123456789ab";

/// A World with each Tool of `tools` installed and pinned in the Default Profile.
fn pinned(tools: &[&str]) -> World {
    let world = World::new();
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

#[test]
fn a_stopped_pinned_tool_shows_its_pin_and_state() {
    let world = pinned(&["alpha"]);

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!("default alpha {KEY} stopped, disabled\n")
    );
    assert_eq!(out.stderr, "");
}

#[test]
fn rows_show_every_state_and_whether_each_instance_is_enabled() {
    let world = pinned(&["alpha", "bravo", "charlie", "delta"]);
    set(&world, "alpha", "default", UnitState::Stopped, true);
    set(
        &world,
        "bravo",
        "default",
        UnitState::Restarting { count: 3 },
        true,
    );
    set(
        &world,
        "charlie",
        "default",
        UnitState::Failed { exit: 8 },
        false,
    );
    set(
        &world,
        "delta",
        "default",
        UnitState::Failed { exit: 1 },
        true,
    );

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!(
            "default alpha {KEY} stopped, enabled\n\
             default bravo {KEY} restarting 3, enabled\n\
             default charlie {KEY} failed exit 8, disabled\n\
             default delta {KEY} failed exit 1, enabled\n"
        )
    );
}

#[test]
fn a_running_instance_that_does_not_answer_says_so() {
    let world = pinned(&["alpha"]);
    set(&world, "alpha", "default", UnitState::Running, true);

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!("default alpha {KEY} running, enabled, not answering\n")
    );
}

#[test]
fn a_previous_pin_shows_rollback_available() {
    let world = pinned(&["alpha"]);
    world.install(&world.tool("alpha-2", "alpha", "0.2.0", false));
    let out = world.forgeup(&["pin", "alpha", "0.2.0"]);
    assert_eq!(out.code, 0, "{out:?}");

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        "default alpha 0.2.0+0123456789ab stopped, disabled, rollback available\n"
    );
}

#[test]
fn a_tool_directory_without_a_link_is_data_without_a_pin() {
    let world = pinned(&["alpha"]);
    fs::create_dir_all(world.forge_home.join("profiles/default/bravo")).unwrap();

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!(
            "default alpha {KEY} stopped, disabled\n\
             default bravo - stopped, disabled, data without a pin\n"
        )
    );
}

/// A World with `alpha` pinned in `default` and in `work`, and `bravo` pinned in `work`.
fn two_profiles() -> World {
    let world = pinned(&["alpha", "bravo"]);
    fs::remove_file(world.forge_home.join("profiles/default/forge-bravo")).unwrap();
    fs::create_dir(world.forge_home.join("profiles/work")).unwrap();
    for tool in ["alpha", "bravo"] {
        let out = world.forgeup(&["pin", tool, KEY, "--profile", "work"]);
        assert_eq!(out.code, 0, "{out:?}");
    }
    world
}

#[test]
fn status_covers_every_profile_or_the_one_named() {
    let world = two_profiles();
    let mut environment = world.environment();
    environment.forge_profile = Some("work".into());

    let out = world.forgeup_in(&environment, &["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!(
            "default alpha {KEY} stopped, disabled\n\
             work alpha {KEY} stopped, disabled\n\
             work bravo {KEY} stopped, disabled\n"
        )
    );

    let out = world.forgeup(&["status", "--profile", "work"]);
    assert_eq!(
        out.stdout,
        format!(
            "work alpha {KEY} stopped, disabled\n\
             work bravo {KEY} stopped, disabled\n"
        )
    );

    let out = world.forgeup(&["status", "alpha"]);
    assert_eq!(
        out.stdout,
        format!(
            "default alpha {KEY} stopped, disabled\n\
             work alpha {KEY} stopped, disabled\n"
        )
    );
}

#[test]
fn status_of_a_missing_profile_fails() {
    let world = pinned(&["alpha"]);

    let out = world.forgeup(&["status", "--profile", "nope"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: Profile nope does not exist; run: forgeup profile create nope\n"
    );
}

#[test]
fn status_with_nothing_pinned_says_so() {
    let world = World::new();

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "no Tools in any Profile\n");

    let out = world.forgeup(&["status", "--json"]);
    assert_eq!(out.stdout, "[]\n");
}

#[test]
fn json_rows_cover_every_state_rollback_and_data_without_a_pin() {
    let world = pinned(&["alpha", "bravo", "charlie", "delta"]);
    world.install(&world.tool("alpha-2", "alpha", "0.2.0", false));
    assert_eq!(world.forgeup(&["pin", "alpha", "0.2.0"]).code, 0);
    fs::create_dir_all(world.forge_home.join("profiles/default/echo")).unwrap();
    set(&world, "alpha", "default", UnitState::Running, true);
    set(
        &world,
        "bravo",
        "default",
        UnitState::Restarting { count: 2 },
        true,
    );
    set(
        &world,
        "charlie",
        "default",
        UnitState::Failed { exit: 8 },
        false,
    );

    let out = world.forgeup(&["status", "--json"]);

    assert_eq!(out.code, 0, "{out:?}");
    let rows: Value = serde_json::from_str(&out.stdout).unwrap();
    let row = |tool: &str,
               pinned: Value,
               previous: Value,
               state: &str,
               exit: Value,
               restarts: Value,
               enabled: bool| {
        json!({
            "profile": "default", "tool": tool, "pinned": pinned, "previous": previous,
            "state": state, "exit": exit, "restarts": restarts, "enabled": enabled,
            "running": null,
        })
    };
    assert_eq!(
        rows,
        json!([
            row(
                "alpha",
                json!("0.2.0+0123456789ab"),
                json!(KEY),
                "running",
                Value::Null,
                Value::Null,
                true
            ),
            row(
                "bravo",
                json!(KEY),
                Value::Null,
                "restarting",
                Value::Null,
                json!(2),
                true
            ),
            row(
                "charlie",
                json!(KEY),
                Value::Null,
                "failed",
                json!(8),
                Value::Null,
                false
            ),
            row(
                "delta",
                json!(KEY),
                Value::Null,
                "stopped",
                Value::Null,
                Value::Null,
                false
            ),
            row(
                "echo",
                Value::Null,
                Value::Null,
                "stopped",
                Value::Null,
                Value::Null,
                false
            ),
        ])
    );
}

#[test]
fn status_runs_while_another_forgeup_holds_the_lock() {
    let world = pinned(&["alpha"]);
    let mut held = fs::File::create(world.forge_home.join("forgeup.lock")).unwrap();
    held.lock().unwrap();
    writeln!(held, "4242").unwrap();

    let out = world.forgeup(&["status"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!("default alpha {KEY} stopped, disabled\n")
    );
}
