//! `forgeup logs` against the in-memory fake: the selection, follow and line count it passes to
//! the seam, and the seam's logs on the output.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{LogSelection, fake::Call},
};
use std::fs;
use support::world::World;

fn logs_call(selection: LogSelection, follow: bool, lines: Option<usize>) -> Call {
    Call::Logs {
        selection,
        follow,
        lines,
    }
}

fn instance(tool: &str, profile: &str) -> LogSelection {
    LogSelection::Instance {
        tool: ToolName::new(tool).unwrap(),
        profile: ProfileName::new(profile).unwrap(),
    }
}

/// A World with a `work` Profile and `FORGE_PROFILE=work`, which logs must not narrow by.
fn world() -> (World, forgeup::Environment) {
    let world = World::new();
    fs::create_dir_all(world.forge_home.join("profiles/work")).unwrap();
    world.fake.set_logs("one\ntwo\n");
    let mut environment = world.environment();
    environment.forge_profile = Some("work".into());
    (world, environment)
}

#[test]
fn a_tool_and_a_profile_select_one_instance() {
    let (world, environment) = world();

    let out = world.forgeup_in(
        &environment,
        &[
            "logs",
            "alpha",
            "--profile",
            "work",
            "--follow",
            "--lines",
            "50",
        ],
    );

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "one\ntwo\n");
    assert_eq!(
        world.fake.calls(),
        [logs_call(instance("alpha", "work"), true, Some(50))]
    );
}

#[test]
fn a_tool_alone_selects_that_tool_in_every_profile() {
    let (world, environment) = world();

    let out = world.forgeup_in(&environment, &["logs", "alpha"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        world.fake.calls(),
        [logs_call(
            LogSelection::Tool(ToolName::new("alpha").unwrap()),
            false,
            None
        )]
    );
}

#[test]
fn a_profile_alone_selects_the_whole_profile() {
    let (world, environment) = world();

    let out = world.forgeup_in(&environment, &["logs", "--profile", "work", "--lines", "5"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "one\ntwo\n");
    assert_eq!(
        world.fake.calls(),
        [logs_call(
            LogSelection::Profile(ProfileName::new("work").unwrap()),
            false,
            Some(5)
        )]
    );
}

#[test]
fn neither_selects_everything() {
    let (world, environment) = world();

    let out = world.forgeup_in(&environment, &["logs", "--follow"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "one\ntwo\n");
    assert_eq!(
        world.fake.calls(),
        [logs_call(LogSelection::All, true, None)]
    );
}

#[test]
fn logs_of_a_missing_profile_fail_before_the_seam() {
    let (world, _) = world();

    let out = world.forgeup(&["logs", "--profile", "nope"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: Profile nope does not exist; run: forgeup profile create nope\n"
    );
    assert_eq!(world.fake.calls(), []);
}

#[test]
fn logs_without_systemd_say_how_to_run_the_daemon() {
    let (world, _) = world();
    world.fake.not_init();

    let out = world.forgeup(&["logs", "alpha"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: could not read the logs: systemd is not running here; \
         run `forge-alpha daemon run` yourself\n"
    );
}
