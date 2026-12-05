//! `forgeup status` end to end: real fixture builds run as children by the process fake, so the
//! running build comes from a real status query.
mod support;

use forgeup::Timing;
use serde_json::Value;
use std::time::Duration;
use support::{
    fixture::{Build, fixture_build},
    process::ProcessServiceManager,
    world::World,
};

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

fn ok(world: &World<ProcessServiceManager>, args: &[&str]) -> String {
    let out = world.forgeup(args);
    assert_eq!(out.code, 0, "{out:?}");
    out.stdout
}

#[test]
fn status_shows_the_running_build_and_restart_pending_until_a_restart() {
    let world = world();
    let first = fixture_build(&build("0.1.0"));
    let second = fixture_build(&build("0.2.0"));
    world.install(first.path());
    world.install(second.path());
    ok(&world, &["pin", "fixture", "0.1.0"]);
    ok(&world, &["start", "fixture"]);

    assert_eq!(
        ok(&world, &["status"]),
        "default fixture 0.1.0+111111111111 running, enabled, runs 0.1.0+111111111111\n"
    );

    ok(&world, &["pin", "fixture", "0.2.0"]);

    assert_eq!(
        ok(&world, &["status"]),
        "default fixture 0.2.0+111111111111 running, enabled, runs 0.1.0+111111111111, \
         restart pending, rollback available\n"
    );
    let rows: Value = serde_json::from_str(&ok(&world, &["status", "--json"])).unwrap();
    let running = &rows[0]["running"];
    assert_eq!(running["identity"]["version"], "0.1.0");
    assert!(
        running["started"]
            .as_u64()
            .is_some_and(|started| started > 0)
    );

    ok(&world, &["restart", "fixture"]);

    assert_eq!(
        ok(&world, &["status"]),
        "default fixture 0.2.0+111111111111 running, enabled, runs 0.2.0+111111111111, \
         rollback available\n"
    );

    ok(&world, &["stop", "fixture"]);

    assert_eq!(
        ok(&world, &["status"]),
        "default fixture 0.2.0+111111111111 stopped, disabled, rollback available\n"
    );
}
