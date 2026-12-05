//! `forgeup start`/`stop`/`restart` end to end: real fixture builds run as children by the
//! process fake, with readiness decided by the status query.
mod support;

use forge_tool_contract::client;
use forgeup::Timing;
use std::{path::Path, time::Duration};
use support::{
    fixture::{Build, FixtureBuild, fixture_build},
    process::ProcessServiceManager,
    world::World,
};

const KEY_1: &str = "0.1.0+111111111111";

/// A World on the process fake, with timings short enough for tests.
fn world() -> World<ProcessServiceManager> {
    let mut world = World::with_service(ProcessServiceManager::new());
    world.timing = Timing {
        readiness_deadline: Duration::from_secs(20),
        poll_interval: Duration::from_millis(20),
        ..world.timing
    };
    world
}

fn build(version: &str) -> Build {
    Build {
        version: version.to_owned(),
        ..Build::default()
    }
}

/// Installs and pins `build` in the Default Profile, returning its key.
fn install_and_pin(world: &World<ProcessServiceManager>, build: &FixtureBuild) -> String {
    let out = world.install(build.path());
    let key = out
        .stdout
        .trim()
        .strip_prefix("installed forge-fixture ")
        .expect("an install line")
        .to_owned();
    let out = world.forgeup(&["pin", "fixture", &key]);
    assert_eq!(out.code, 0, "{out:?}");
    key
}

fn socket(world: &World<ProcessServiceManager>) -> std::path::PathBuf {
    world
        .forge_home
        .join("profiles/default/fixture/fixture.sock")
}

fn running_version(socket: &Path) -> String {
    client::status(socket, Duration::from_secs(2))
        .expect("the daemon answers")
        .identity
        .version
}

#[test]
fn start_returns_once_the_pinned_build_is_ready_and_stop_stops_it() {
    let world = world();
    let fixture = fixture_build(&Build::default());
    assert_eq!(install_and_pin(&world, &fixture), KEY_1);

    let out = world.forgeup(&["start", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "started forge-fixture in default\n");
    assert_eq!(running_version(&socket(&world)), "0.1.0");

    let out = world.forgeup(&["stop", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "stopped forge-fixture in default\n");
    assert!(!world.fake.is_running("fixture", "default"));
    assert!(client::status(&socket(&world), Duration::from_secs(2)).is_err());
}

#[test]
fn restart_picks_up_a_new_pin_that_start_only_warned_about() {
    let world = world();
    let old = fixture_build(&build("0.1.0"));
    let new = fixture_build(&build("0.2.0"));
    install_and_pin(&world, &old);
    assert_eq!(world.forgeup(&["start", "fixture"]).code, 0);
    let new_key = install_and_pin(&world, &new);

    let out = world.forgeup(&["start", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "forge-fixture in default is already running\n");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: warning: `forge-fixture` in `default` still runs `{KEY_1}`; \
             run `forgeup restart fixture`\n"
        )
    );
    assert_eq!(running_version(&socket(&world)), "0.1.0");

    let out = world.forgeup(&["restart", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, "restarted forge-fixture in default\n");
    assert_eq!(running_version(&socket(&world)), "0.2.0");
    assert_eq!(new_key, "0.2.0+111111111111");

    let out = world.forgeup(&["start", "fixture"]);
    assert_eq!(out.stderr, "", "no warning once the pin runs");
}

#[test]
fn a_build_that_exits_8_on_start_needs_an_operator_and_shows_its_log_lines() {
    let world = world();
    let fixture = fixture_build(&Build {
        exit_code_on_start: Some(8),
        ..Build::default()
    });
    install_and_pin(&world, &fixture);

    let out = world.forgeup(&["start", "fixture"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(out.stdout, "");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture in default needs an operator (exit 8); its last log lines:\n    \
         forge-fixture: exiting with 8 on start, as this build is told to\n"
    );
}

#[test]
fn a_failed_migration_needs_an_operator_and_shows_its_log_lines() {
    let world = world();
    let data = world.forge_home.join("profiles/default/fixture");
    std::fs::create_dir_all(&data).unwrap();
    support::fixture::write_store(&data, 1);
    let fixture = fixture_build(&Build {
        schema: 2,
        fail_migration: true,
        ..Build::default()
    });
    install_and_pin(&world, &fixture);

    let out = world.forgeup(&["start", "fixture"]);

    assert_eq!(out.code, 1, "{out:?}");
    let mut lines = out.stderr.lines();
    assert_eq!(
        lines.next(),
        Some("forgeup: forge-fixture in default needs an operator (exit 8); its last log lines:")
    );
    let logs: Vec<&str> = lines.collect();
    assert!(!logs.is_empty(), "{out:?}");
    assert!(
        logs.iter()
            .all(|line| line.starts_with("    forge-fixture: ")),
        "{out:?}"
    );
    assert!(out.stderr.contains("migrat"), "{out:?}");
}

#[test]
fn a_daemon_still_starting_at_the_deadline_is_reported_and_left_running() {
    let mut world = world();
    world.timing.readiness_deadline = Duration::from_millis(300);
    let fixture = fixture_build(&Build {
        start_delay_ms: 60_000,
        ..Build::default()
    });
    install_and_pin(&world, &fixture);

    let out = world.forgeup(&["start", "fixture"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: forge-fixture in default is still starting, see `forgeup logs fixture`\n"
    );
    assert!(world.fake.is_running("fixture", "default"));
}
