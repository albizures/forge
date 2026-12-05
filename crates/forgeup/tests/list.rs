//! `forgeup list`: each Tool's builds, and the Profiles that pin them or hold them as previous.
mod support;

use serde_json::json;
use std::{fs, os::unix::fs::symlink};
use support::world::{self as stand_ins, World};

const OLD: &str = "0.3.0+0123456789ab";
const NEW: &str = "0.4.0+0123456789ab";

/// Links `profiles/<profile>/<link>` to the `fixture` build `key`, as `pin` would.
fn link(world: &World, profile: &str, link: &str, key: &str) {
    let dir = world.forge_home.join("profiles").join(profile);
    fs::create_dir_all(&dir).unwrap();
    symlink(
        format!("../../tools/fixture/{key}/forge-fixture"),
        dir.join(link),
    )
    .unwrap();
}

fn two_builds_in_three_profiles() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    world.install(&world.tool("other", "other", "1.0.0", false));
    link(&world, "default", "forge-fixture", NEW);
    link(&world, "default", "forge-fixture.previous", OLD);
    link(&world, "lab", "forge-fixture", NEW);
    link(&world, "work", "forge-fixture", OLD);
    // Not a Profile name: ignored.
    link(&world, "Bad", "forge-fixture", OLD);
    world
}

#[test]
fn list_prints_each_build_with_its_pins_and_previous_pins() {
    let world = two_builds_in_three_profiles();

    let out = world.forgeup(&["list"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!(
            "fixture {OLD}  pinned by work  previous in default\n\
             fixture {NEW}  pinned by default, lab\n\
             other 1.0.0+0123456789ab\n"
        )
    );
}

#[test]
fn list_json_gives_tool_key_identity_pins_and_previous_pins() {
    let world = two_builds_in_three_profiles();

    let out = world.forgeup(&["list", "--json"]);

    assert_eq!(out.code, 0, "{out:?}");
    let identity = |name: &str, version: &str| json!({"name": name, "version": version, "commit": stand_ins::COMMIT, "dirty": false, "contract": 1});
    let listed: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(
        listed,
        json!([
            {"tool": "fixture", "key": OLD, "identity": identity("fixture", "0.3.0"),
             "pinned_by": ["work"], "previous_in": ["default"]},
            {"tool": "fixture", "key": NEW, "identity": identity("fixture", "0.4.0"),
             "pinned_by": ["default", "lab"], "previous_in": []},
            {"tool": "other", "key": "1.0.0+0123456789ab", "identity": identity("other", "1.0.0"),
             "pinned_by": [], "previous_in": []},
        ])
    );
}

#[test]
fn list_of_an_empty_forge_home_writes_nothing() {
    let world = World::new();

    let plain = world.forgeup(&["list"]);
    let json = world.forgeup(&["list", "--json"]);

    assert_eq!(
        (plain.code, plain.stdout.as_str()),
        (0, "no Tools installed\n")
    );
    assert_eq!((json.code, json.stdout.as_str()), (0, "[]\n"));
    assert!(!world.forge_home.exists());
}
