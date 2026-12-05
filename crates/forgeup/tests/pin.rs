//! `forgeup pin`: Profile selection, key resolution, `.previous` rotation, and the restart
//! warning.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, UnitState, fake::Call},
};
use std::{fs, path::Path};
use support::world::World;

const OLD: &str = "0.3.0+0123456789ab";
const NEW: &str = "0.4.0+0123456789ab";

/// A World with the fixture Tool's `0.3.0` and `0.4.0` builds installed.
fn two_builds() -> World {
    let world = World::new();
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    world
}

fn target(link: &Path) -> String {
    fs::read_link(link).unwrap().to_str().unwrap().to_owned()
}

fn pinned_to(key: &str) -> String {
    format!("../../tools/fixture/{key}/forge-fixture")
}

#[test]
fn pinning_creates_the_default_profile_and_links_the_build() {
    let world = two_builds();

    let out = world.forgeup(&["pin", "fixture", OLD]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!("pinned forge-fixture {OLD} in default\n")
    );
    let profile = world.forge_home.join("profiles/default");
    assert_eq!(target(&profile.join("forge-fixture")), pinned_to(OLD));
    assert!(profile.join("forge-fixture").exists(), "the link resolves");
    assert!(!profile.join("forge-fixture.previous").exists());
    assert_eq!(support::world::mode(&profile), 0o700);
}

#[test]
fn a_prefix_of_exactly_one_key_pins_that_key() {
    let world = two_builds();

    let out = world.forgeup(&["pin", "fixture", "0.4"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!("pinned forge-fixture {NEW} in default\n")
    );
    assert_eq!(
        target(&world.forge_home.join("profiles/default/forge-fixture")),
        pinned_to(NEW)
    );
}

#[test]
fn an_ambiguous_prefix_lists_the_keys_it_matches_and_pins_nothing() {
    let world = two_builds();
    world.install(&world.tool("other", "fixture", "1.0.0", false));

    let out = world.forgeup(&["pin", "fixture", "0."]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: \"0.\" matches several builds of forge-fixture: {OLD}, {NEW}; give more of the key\n"
        )
    );
    assert!(!world.forge_home.join("profiles").exists());
}

#[test]
fn a_key_matching_nothing_names_the_installed_keys() {
    let world = two_builds();

    let out = world.forgeup(&["pin", "fixture", "0.5"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        format!("forgeup: no build of forge-fixture matches \"0.5\"; installed: {OLD}, {NEW}\n")
    );
    assert!(!world.forge_home.join("profiles").exists());
}

#[test]
fn a_tool_with_no_builds_is_refused_with_the_install_command() {
    let world = World::new();

    let out = world.forgeup(&["pin", "fixture", "0.3"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: no build of forge-fixture is installed; run: forgeup install <path>\n"
    );
    assert!(!world.forge_home.join("profiles").exists());
}

#[test]
fn a_missing_profile_other_than_default_is_refused_with_the_create_command() {
    let world = two_builds();

    let out = world.forgeup(&["pin", "fixture", OLD, "--profile", "work"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: Profile work does not exist; run: forgeup profile create work\n"
    );
    assert!(!world.forge_home.join("profiles/work").exists());
}

#[test]
fn the_profile_flag_wins_over_forge_profile() {
    let world = two_builds();
    for profile in ["work", "play"] {
        fs::create_dir_all(world.forge_home.join("profiles").join(profile)).unwrap();
    }
    let mut environment = world.environment();
    environment.forge_profile = Some("play".into());

    let out = world.forgeup_in(&environment, &["pin", "fixture", OLD, "--profile", "work"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stdout, format!("pinned forge-fixture {OLD} in work\n"));
    assert!(
        world
            .forge_home
            .join("profiles/work/forge-fixture")
            .exists()
    );
    assert!(
        !world
            .forge_home
            .join("profiles/play/forge-fixture")
            .exists()
    );
}

#[test]
fn forge_profile_selects_the_profile_and_empty_means_default() {
    let world = two_builds();
    fs::create_dir_all(world.forge_home.join("profiles/play")).unwrap();
    let mut environment = world.environment();

    environment.forge_profile = Some("play".into());
    let play = world.forgeup_in(&environment, &["pin", "fixture", OLD]);
    environment.forge_profile = Some("".into());
    let default = world.forgeup_in(&environment, &["pin", "fixture", NEW]);

    assert_eq!(play.stdout, format!("pinned forge-fixture {OLD} in play\n"));
    assert_eq!(
        default.stdout,
        format!("pinned forge-fixture {NEW} in default\n")
    );
    assert_eq!(
        target(&world.forge_home.join("profiles/play/forge-fixture")),
        pinned_to(OLD)
    );
    assert_eq!(
        target(&world.forge_home.join("profiles/default/forge-fixture")),
        pinned_to(NEW)
    );
}

#[test]
fn an_invalid_profile_name_is_refused() {
    let world = two_builds();
    let mut environment = world.environment();
    environment.forge_profile = Some("Bad".into());

    let flag = world.forgeup(&["pin", "fixture", OLD, "--profile", "../x"]);
    let variable = world.forgeup_in(&environment, &["pin", "fixture", OLD]);

    assert_eq!(flag.code, 1, "{flag:?}");
    assert!(
        flag.stderr.contains("\"../x\" is not a Profile name"),
        "{flag:?}"
    );
    assert_eq!(variable.code, 1, "{variable:?}");
    assert!(
        variable
            .stderr
            .starts_with("forgeup: FORGE_PROFILE: \"Bad\" is not a Profile name"),
        "{variable:?}"
    );
    assert!(!world.forge_home.join("profiles").exists());
}

#[test]
fn a_new_key_rotates_the_old_pin_into_previous() {
    let world = two_builds();
    world.install(&world.tool("third", "fixture", "0.5.0", false));
    let profile = world.forge_home.join("profiles/default");

    world.forgeup(&["pin", "fixture", OLD]);
    let second = world.forgeup(&["pin", "fixture", NEW]);

    assert_eq!(second.code, 0, "{second:?}");
    assert_eq!(target(&profile.join("forge-fixture")), pinned_to(NEW));
    assert_eq!(
        target(&profile.join("forge-fixture.previous")),
        pinned_to(OLD)
    );

    let third = world.forgeup(&["pin", "fixture", "0.5"]);

    assert_eq!(third.code, 0, "{third:?}");
    assert_eq!(
        target(&profile.join("forge-fixture")),
        pinned_to("0.5.0+0123456789ab")
    );
    assert_eq!(
        target(&profile.join("forge-fixture.previous")),
        pinned_to(NEW)
    );
    let mut names: Vec<String> = fs::read_dir(&profile)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["forge-fixture", "forge-fixture.previous"]);
}

#[test]
fn repinning_the_pinned_key_changes_nothing_previous_included() {
    let world = two_builds();
    let profile = world.forge_home.join("profiles/default");
    world.forgeup(&["pin", "fixture", OLD]);
    world.forgeup(&["pin", "fixture", NEW]);

    let out = world.forgeup(&["pin", "fixture", "0.4"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout,
        format!("forge-fixture {NEW} is already pinned in default\n")
    );
    assert_eq!(target(&profile.join("forge-fixture")), pinned_to(NEW));
    assert_eq!(
        target(&profile.join("forge-fixture.previous")),
        pinned_to(OLD)
    );
}

#[test]
fn a_socket_path_over_the_limit_is_refused_naming_it_and_its_length() {
    // Pad the Forge Home so a 32-byte Profile's socket is 108 bytes and the Default's fits.
    let dir = World::new().dir().as_os_str().len();
    let world = World::new().with_forge_home(&"h".repeat(44 - dir));
    world.install(&world.tool("a", "fixture", "0.3.0", false));
    let long = "p".repeat(32);
    fs::create_dir_all(world.forge_home.join("profiles").join(&long)).unwrap();
    let socket = world
        .forge_home
        .join(format!("profiles/{long}/fixture/fixture.sock"));
    assert_eq!(socket.as_os_str().len(), 108);

    let out = world.forgeup(&["pin", "fixture", OLD, "--profile", &long]);

    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr.contains(&format!(
            "the socket path {} is 108 bytes",
            socket.display()
        )),
        "{}",
        out.stderr
    );
    assert!(
        !world
            .forge_home
            .join("profiles")
            .join(&long)
            .join("forge-fixture")
            .exists()
    );
}

fn set_state(world: &World, profile: &str, state: UnitState) {
    world.fake.set_state(
        &ToolName::new("fixture").unwrap(),
        &ProfileName::new(profile).unwrap(),
        InstanceState {
            state,
            enabled: true,
        },
    );
}

#[test]
fn repinning_a_running_instance_warns_to_restart_and_leaves_the_daemon_alone() {
    let world = two_builds();
    world.forgeup(&["pin", "fixture", OLD]);
    set_state(&world, "default", UnitState::Running);

    let out = world.forgeup(&["pin", "fixture", NEW]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: warning: `forge-fixture` in `default` still runs `{OLD}`; run `forgeup restart fixture`\n"
        )
    );
    assert_eq!(
        world.fake.calls(),
        [
            Call::InstallTool("fixture".into()),
            Call::InstallTool("fixture".into())
        ]
    );
}

#[test]
fn the_restart_warning_names_a_profile_other_than_default() {
    let world = two_builds();
    fs::create_dir_all(world.forge_home.join("profiles/work")).unwrap();
    world.forgeup(&["pin", "fixture", OLD, "--profile", "work"]);
    set_state(&world, "work", UnitState::Restarting { count: 2 });

    let out = world.forgeup(&["pin", "fixture", NEW, "--profile", "work"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: warning: `forge-fixture` in `work` still runs `{OLD}`; run `forgeup restart fixture --profile work`\n"
        )
    );
}

#[test]
fn a_stopped_or_failed_instance_gets_no_warning() {
    let world = two_builds();
    world.forgeup(&["pin", "fixture", OLD]);
    set_state(&world, "default", UnitState::Failed { exit: 8 });

    let out = world.forgeup(&["pin", "fixture", NEW]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(out.stderr, "");
}
