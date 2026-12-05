//! A cloned Profile end to end: real fixture builds run as children by the process fake.
mod support;

use forge_tool_contract::client;
use forgeup::Timing;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use support::{
    fixture::{Build, fixture_build, read_store},
    process::ProcessServiceManager,
    world::World,
};

const KEY_1: &str = "0.1.0+111111111111";
const KEY_2: &str = "0.2.0+111111111111";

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

fn data_dir(world: &World<ProcessServiceManager>, profile: &str) -> PathBuf {
    world
        .forge_home
        .join("profiles")
        .join(profile)
        .join("fixture")
}

fn running_version(data_dir: &Path) -> String {
    client::status(&data_dir.join("fixture.sock"), Duration::from_secs(2))
        .expect("the daemon answers")
        .identity
        .version
}

fn ok(world: &World<ProcessServiceManager>, args: &[&str]) -> String {
    let out = world.forgeup(args);
    assert_eq!(out.code, 0, "{args:?}: {out:?}");
    out.stdout
}

#[test]
fn a_clone_of_a_stopped_profile_runs_and_upgrades_independently_of_its_source() {
    let world = world();
    let old = fixture_build(&Build::default());
    let new = fixture_build(&Build {
        version: "0.2.0".to_owned(),
        schema: 2,
        ..Build::default()
    });
    world.install(old.path());
    world.install(new.path());
    ok(&world, &["pin", "fixture", KEY_1]);
    ok(&world, &["start", "fixture"]);
    ok(&world, &["stop", "fixture"]);
    let (source, clone) = (data_dir(&world, "default"), data_dir(&world, "lab"));
    assert_eq!(read_store(&source), Some(1), "the source has a store");

    assert_eq!(
        ok(&world, &["profile", "create", "lab", "--from", "default"]),
        "created Profile lab from default\n"
    );
    ok(&world, &["start", "fixture", "--profile", "lab"]);
    ok(&world, &["start", "fixture"]);

    assert!(world.fake.is_running("fixture", "lab"));
    assert!(world.fake.is_running("fixture", "default"));
    assert_ne!(
        world.fake.pid("fixture", "lab"),
        world.fake.pid("fixture", "default")
    );
    assert_eq!(running_version(&clone), "0.1.0");
    assert_eq!(running_version(&source), "0.1.0");

    ok(&world, &["pin", "fixture", KEY_2, "--profile", "lab"]);
    ok(&world, &["restart", "fixture", "--profile", "lab"]);

    assert_eq!(running_version(&clone), "0.2.0");
    assert_eq!(read_store(&clone), Some(2), "the clone's store migrated");
    assert_eq!(running_version(&source), "0.1.0");
    assert_eq!(read_store(&source), Some(1), "the source's store did not");

    ok(&world, &["stop", "fixture", "--profile", "lab"]);

    assert!(!world.fake.is_running("fixture", "lab"));
    assert!(world.fake.is_running("fixture", "default"));
    assert_eq!(running_version(&source), "0.1.0");
}
