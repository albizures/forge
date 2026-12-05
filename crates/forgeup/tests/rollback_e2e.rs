//! `forgeup rollback` end to end: real fixture builds run as children by the process fake, with
//! the previous build's `contract restore` putting a store back.
mod support;

use forge_tool_contract::client;
use forgeup::Timing;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use support::{
    fixture::{Build, FixtureBuild, fixture_build, read_backups, read_store},
    process::ProcessServiceManager,
    world::World,
};

const OLD: &str = "0.1.0+111111111111";
const NEW: &str = "0.2.0+111111111111";

fn world() -> World<ProcessServiceManager> {
    let mut world = World::with_service(ProcessServiceManager::new());
    world.timing = Timing {
        readiness_deadline: Duration::from_secs(20),
        poll_interval: Duration::from_millis(20),
        ..world.timing
    };
    world
}

fn build(version: &str, schema: u32) -> Build {
    Build {
        version: version.to_owned(),
        schema,
        ..Build::default()
    }
}

fn install_and_pin(world: &World<ProcessServiceManager>, build: &FixtureBuild, key: &str) {
    world.install(build.path());
    let out = world.forgeup(&["pin", "fixture", key]);
    assert_eq!(out.code, 0, "{out:?}");
}

fn profile(world: &World<ProcessServiceManager>) -> PathBuf {
    world.forge_home.join("profiles/default")
}

fn data(world: &World<ProcessServiceManager>) -> PathBuf {
    profile(world).join("fixture")
}

fn pin(world: &World<ProcessServiceManager>) -> Option<PathBuf> {
    fs::read_link(profile(world).join("forge-fixture")).ok()
}

fn previous(world: &World<ProcessServiceManager>) -> Option<PathBuf> {
    fs::read_link(profile(world).join("forge-fixture.previous")).ok()
}

fn target(key: &str) -> PathBuf {
    PathBuf::from(format!("../../tools/fixture/{key}/forge-fixture"))
}

fn running_version(socket: &Path) -> String {
    client::status(socket, Duration::from_secs(2))
        .expect("the daemon answers")
        .identity
        .version
}

#[test]
fn rolling_back_an_upgrade_restores_the_backup_repins_and_restarts_the_old_build() {
    let world = world();
    let old = fixture_build(&build("0.1.0", 1));
    let new = fixture_build(&build("0.2.0", 2));
    install_and_pin(&world, &old, OLD);
    assert_eq!(world.forgeup(&["start", "fixture"]).code, 0);
    install_and_pin(&world, &new, NEW);
    assert_eq!(world.forgeup(&["restart", "fixture"]).code, 0);
    assert_eq!(read_store(&data(&world)), Some(2));
    assert_eq!(read_backups(&data(&world)), [(1, 1)]);

    let out = world.forgeup(&["rollback", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines[0], "stopped forge-fixture in default");
    assert!(lines[1].starts_with("restored backup 1"), "{out:?}");
    assert_eq!(
        lines[2..],
        [
            format!("rolled back forge-fixture in default to {OLD}"),
            "started forge-fixture in default".to_owned(),
        ]
    );
    assert_eq!(read_store(&data(&world)), Some(1));
    assert_eq!(pin(&world), Some(target(OLD)));
    assert_eq!(previous(&world), None);
    assert_eq!(running_version(&data(&world).join("fixture.sock")), "0.1.0");
}

#[test]
fn a_rollback_with_no_openable_backup_changes_nothing_but_stopping_the_instance() {
    let world = world();
    let old = fixture_build(&build("0.1.0", 1));
    let new = fixture_build(&build("0.2.0", 2));
    install_and_pin(&world, &old, OLD);
    install_and_pin(&world, &new, NEW);
    // The new build creates the store at its own schema, so no backup exists.
    assert_eq!(world.forgeup(&["start", "fixture"]).code, 0);

    let out = world.forgeup(&["rollback", "fixture"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(out.stdout, "stopped forge-fixture in default\n");
    assert_eq!(
        out.stderr,
        "forgeup: could not roll back forge-fixture in default, which stays stopped: \
         no backup this build can open: the store has schema 2, newer than this build's 1\n"
    );
    assert_eq!(pin(&world), Some(target(NEW)));
    assert_eq!(previous(&world), Some(target(OLD)));
    assert_eq!(read_store(&data(&world)), Some(2));
    assert_eq!(read_backups(&data(&world)), []);
    assert!(!world.fake.is_running("fixture", "default"));
    assert_eq!(
        world.forgeup(&["start", "fixture"]).stdout,
        "started forge-fixture in default\n",
        "the instance was left stopped"
    );
}

#[test]
fn an_instance_that_failed_its_upgrade_with_exit_8_comes_back_on_the_old_build() {
    let world = world();
    let old = fixture_build(&build("0.1.0", 1));
    let new = fixture_build(&Build {
        fail_migration: true,
        ..build("0.2.0", 2)
    });
    install_and_pin(&world, &old, OLD);
    assert_eq!(world.forgeup(&["start", "fixture"]).code, 0);
    install_and_pin(&world, &new, NEW);
    let out = world.forgeup(&["restart", "fixture"]);
    assert!(out.stderr.contains("needs an operator (exit 8)"), "{out:?}");

    let out = world.forgeup(&["rollback", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        out.stdout.starts_with("stopped forge-fixture in default\n"),
        "{out:?}"
    );
    assert!(
        out.stdout.ends_with(&format!(
            "rolled back forge-fixture in default to {OLD}\nstarted forge-fixture in default\n"
        )),
        "{out:?}"
    );
    assert_eq!(pin(&world), Some(target(OLD)));
    assert_eq!(running_version(&data(&world).join("fixture.sock")), "0.1.0");
}

#[test]
fn a_stopped_instance_is_not_started_by_rollback() {
    let world = world();
    let old = fixture_build(&build("0.1.0", 1));
    let new = fixture_build(&build("0.2.0", 2));
    install_and_pin(&world, &old, OLD);
    assert_eq!(world.forgeup(&["start", "fixture"]).code, 0);
    install_and_pin(&world, &new, NEW);
    assert_eq!(world.forgeup(&["restart", "fixture"]).code, 0);
    assert_eq!(world.forgeup(&["stop", "fixture"]).code, 0);

    let out = world.forgeup(&["rollback", "fixture"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(out.stdout.starts_with("restored backup 1"), "{out:?}");
    assert!(
        out.stdout
            .ends_with(&format!("rolled back forge-fixture in default to {OLD}\n")),
        "{out:?}"
    );
    assert_eq!(read_store(&data(&world)), Some(1));
    assert!(!world.fake.is_running("fixture", "default"));
}
