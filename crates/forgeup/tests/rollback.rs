//! `forgeup rollback` against the in-memory fake: refusals, which seam calls it makes, and what a
//! failed restore leaves. Stand-in builds answer `contract restore` with a line and an exit code.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{
    ProfileName,
    service::{InstanceState, UnitState, fake::Call},
};
use std::{fs, path::Path};
use support::world::{World, identity};

const OLD: &str = "0.1.0+0123456789ab";
const NEW: &str = "0.2.0+0123456789ab";

/// A stand-in `forge-alpha` at `version` whose `contract restore` prints `line` and exits `code`.
fn build(world: &World, version: &str, line: &str, code: i32) -> std::path::PathBuf {
    let identity = identity("alpha", version, false);
    world.script(
        version,
        "forge-alpha",
        &format!(
            "if [ \"$1 $2\" = \"contract identity\" ]; then\n\
             cat <<'JSON'\n{identity}\nJSON\nexit 0\nfi\n\
             if [ \"$1 $2 $3\" = \"contract restore --dir\" ]; then\n\
             echo \"{line} $4\"\nexit {code}\nfi\nexit 2\n"
        ),
    )
}

/// A World with OLD then NEW of `alpha` pinned in the Default Profile, so OLD is `.previous`.
/// OLD's restore prints `line` and exits `code`.
fn upgraded(line: &str, code: i32) -> World {
    let mut world = World::new();
    world.timing.readiness_deadline = std::time::Duration::from_millis(100);
    world.install(&build(&world, "0.1.0", line, code));
    world.install(&build(&world, "0.2.0", "never run", 0));
    for key in [OLD, NEW] {
        let out = world.forgeup(&["pin", "alpha", key]);
        assert_eq!(out.code, 0, "{out:?}");
    }
    world
}

fn set(world: &World, state: UnitState, enabled: bool) {
    world.fake.set_state(
        &ToolName::new("alpha").unwrap(),
        &ProfileName::default_profile(),
        InstanceState { state, enabled },
    );
}

fn lifecycle_calls(world: &World) -> Vec<Call> {
    world
        .fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::Start(..) | Call::Stop(..) | Call::Restart(..)))
        .collect()
}

fn profile(world: &World) -> std::path::PathBuf {
    world.forge_home.join("profiles/default")
}

fn link(path: &Path) -> Option<String> {
    fs::read_link(path)
        .ok()
        .map(|target| target.display().to_string())
}

fn target(key: &str) -> String {
    format!("../../tools/alpha/{key}/forge-alpha")
}

#[test]
fn rollback_refuses_without_a_previous_pin() {
    let world = World::new();
    world.install(&build(&world, "0.1.0", "restored", 0));
    assert_eq!(world.forgeup(&["pin", "alpha", OLD]).code, 0);

    let out = world.forgeup(&["rollback", "alpha"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: rollback isn't available for forge-alpha in default: it has no previous pin\n"
    );
    assert_eq!(
        link(&profile(&world).join("forge-alpha")),
        Some(target(OLD))
    );
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn rollback_refuses_when_the_previous_build_was_removed() {
    let world = upgraded("restored", 0);
    let build = world.forge_home.join("tools/alpha").join(OLD);
    fs::remove_dir_all(&build).unwrap();

    let out = world.forgeup(&["rollback", "alpha"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: rollback isn't available for forge-alpha in default: \
             its previous build {OLD} is no longer installed\n"
        )
    );
    assert_eq!(
        link(&profile(&world).join("forge-alpha")),
        Some(target(NEW))
    );
    assert_eq!(
        link(&profile(&world).join("forge-alpha.previous")),
        Some(target(OLD))
    );
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn rollback_of_a_stopped_disabled_instance_restores_and_repins_without_starting_it() {
    let world = upgraded("restored backup 1 in", 0);

    let out = world.forgeup(&["rollback", "alpha"]);

    assert_eq!(out.code, 0, "{out:?}");
    let data = profile(&world).join("alpha");
    assert_eq!(
        out.stdout,
        format!(
            "restored backup 1 in {}\nrolled back forge-alpha in default to {OLD}\n",
            data.display()
        )
    );
    assert_eq!(out.stderr, "");
    assert_eq!(
        link(&profile(&world).join("forge-alpha")),
        Some(target(OLD))
    );
    assert!(fs::symlink_metadata(profile(&world).join("forge-alpha.previous")).is_err());
    assert_eq!(lifecycle_calls(&world), []);
}

#[test]
fn a_failed_restore_leaves_the_pins_and_the_stopped_instance_and_reports_the_tools_line() {
    let world = upgraded("no backup this build can open in", 1);
    set(&world, UnitState::Running, true);

    let out = world.forgeup(&["rollback", "alpha"]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(out.stdout, "stopped forge-alpha in default\n");
    let data = profile(&world).join("alpha");
    assert_eq!(
        out.stderr,
        format!(
            "forgeup: could not roll back forge-alpha in default, which stays stopped: \
             no backup this build can open in {}\n",
            data.display()
        )
    );
    assert_eq!(
        link(&profile(&world).join("forge-alpha")),
        Some(target(NEW))
    );
    assert_eq!(
        link(&profile(&world).join("forge-alpha.previous")),
        Some(target(OLD))
    );
    assert_eq!(
        lifecycle_calls(&world),
        [Call::Stop("alpha".to_owned(), "default".to_owned())]
    );
}

#[test]
fn a_running_but_disabled_instance_is_stopped_and_not_started_again() {
    let world = upgraded("restored", 0);
    set(&world, UnitState::Running, false);

    let out = world.forgeup(&["rollback", "alpha"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        lifecycle_calls(&world),
        [Call::Stop("alpha".to_owned(), "default".to_owned())]
    );
    assert_eq!(
        link(&profile(&world).join("forge-alpha")),
        Some(target(OLD))
    );
}

#[test]
fn an_unreadable_profile_is_an_error_not_a_missing_previous_pin() {
    use std::os::unix::fs::PermissionsExt;
    let world = upgraded("restored", 0);
    let dir = profile(&world);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o400)).unwrap();

    let out = world.forgeup(&["rollback", "alpha"]);

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr.starts_with(&format!(
            "forgeup: could not read {}: ",
            dir.join("forge-alpha.previous").display()
        )),
        "{out:?}"
    );
    assert_eq!(lifecycle_calls(&world), []);
}
