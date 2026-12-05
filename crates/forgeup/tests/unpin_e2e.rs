//! `forgeup unpin` end to end: a real fixture build run by the process fake is stopped and
//! unpinned, after which its last build can be removed.
mod support;

use forgeup::Timing;
use std::time::Duration;
use support::{
    fixture::{Build, fixture_build},
    process::ProcessServiceManager,
    world::World,
};

const KEY: &str = "0.1.0+111111111111";

#[test]
fn a_stopped_and_unpinned_tool_in_the_default_profile_can_lose_its_last_build() {
    let mut world = World::with_service(ProcessServiceManager::new());
    world.timing = Timing {
        readiness_deadline: Duration::from_secs(20),
        poll_interval: Duration::from_millis(20),
        ..world.timing
    };
    let fixture = fixture_build(&Build::default());
    world.install(fixture.path());
    let run = |args: &[&str]| {
        let out = world.forgeup(args);
        assert_eq!(out.code, 0, "{args:?}: {out:?}");
        out
    };
    run(&["pin", "fixture", KEY]);
    run(&["start", "fixture"]);

    let refused = world.forgeup(&["unpin", "fixture"]);
    assert_eq!(refused.code, 1, "{refused:?}");
    assert_eq!(
        refused.stderr,
        "forgeup: forge-fixture is running in Profile default; stop it first: forgeup stop fixture\n"
    );

    run(&["stop", "fixture"]);
    let out = run(&["unpin", "fixture"]);
    assert_eq!(out.stdout, "unpinned forge-fixture in default\n");
    let out = run(&["remove", "fixture", KEY]);

    assert_eq!(
        out.stdout,
        format!(
            "removed forge-fixture {KEY}\n\
             removed forge-fixture's shim and service template: no build of it is left\n"
        )
    );
    assert!(!world.forge_home.join("tools/fixture").exists());
    assert!(!world.forge_home.join("bin/forge-fixture").exists());
    assert!(
        world.forge_home.join("profiles/default/fixture").is_dir(),
        "the Tool's data stays"
    );
}
