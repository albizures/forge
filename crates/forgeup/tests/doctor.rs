//! `forgeup doctor`: grades the setup ok, warn or fail, and never changes anything.
mod support;

use forgeup::{
    Environment,
    service::{Checks, TemplateOwner},
};
use serde_json::json;
use std::{ffi::OsString, fs, os::unix::fs::symlink, path::Path};
use support::world::World;

/// A World whose service manager and shell both have `$FORGE_HOME/bin` on PATH.
fn healthy() -> World {
    let world = World::new();
    world.fake.set_checks(Checks {
        systemd_is_init: true,
        linger: Some(true),
        journal_persistent: Some(true),
        manager_path: Some(path_with_bin(&world)),
    });
    world
}

fn path_with_bin(world: &World) -> OsString {
    OsString::from(format!("/usr/bin:{}/bin", world.forge_home.display()))
}

fn environment(world: &World) -> Environment {
    Environment {
        path: Some(path_with_bin(world)),
        ..world.environment()
    }
}

/// The lines doctor printed with grade `grade`.
fn graded<'a>(stdout: &'a str, grade: &str) -> Vec<&'a str> {
    stdout
        .lines()
        .filter(|line| line.split_whitespace().next() == Some(grade))
        .collect()
}

#[test]
fn a_clean_empty_setup_is_all_ok_and_exits_0() {
    let world = healthy();

    let out = world.forgeup_in(&environment(&world), &["doctor"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(!out.stdout.is_empty());
    assert_eq!(graded(&out.stdout, "warn"), Vec::<&str>::new(), "{out:?}");
    assert_eq!(graded(&out.stdout, "fail"), Vec::<&str>::new(), "{out:?}");
    assert_eq!(
        out.stdout.lines().count(),
        graded(&out.stdout, "ok").len(),
        "{out:?}"
    );
}

/// The lines doctor printed for `check`.
fn lines<'a>(stdout: &'a str, check: &str) -> Vec<&'a str> {
    stdout
        .lines()
        .filter(|line| line.split_whitespace().nth(1) == Some(&format!("{check}:")))
        .collect()
}

/// Runs doctor with the healthy environment.
fn doctor(world: &World) -> support::world::Out {
    world.forgeup_in(&environment(world), &["doctor"])
}

fn set_checks(world: &World, change: impl FnOnce(&mut Checks)) {
    let mut checks = Checks {
        systemd_is_init: true,
        linger: Some(true),
        journal_persistent: Some(true),
        manager_path: Some(path_with_bin(world)),
    };
    change(&mut checks);
    world.fake.set_checks(checks);
}

/// Asserts doctor exits 0 and grades `check` with exactly `expected`.
fn assert_warns(world: &World, check: &str, expected: &[&str]) {
    let out = doctor(world);
    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(lines(&out.stdout, check), expected, "{out:?}");
    assert_eq!(graded(&out.stdout, "fail"), Vec::<&str>::new(), "{out:?}");
}

#[test]
fn systemd_not_being_init_warns_and_skips_the_checks_that_need_it() {
    let world = healthy();
    world.fake.not_init();

    let out = doctor(&world);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        lines(&out.stdout, "systemd"),
        [
            "warn systemd: systemd is not init, so forgeup can't run Tools; run `forge-<tool> daemon run` yourself"
        ]
    );
    for check in ["linger", "journal", "manager-path"] {
        assert_eq!(lines(&out.stdout, check), Vec::<&str>::new(), "{out:?}");
    }
}

#[test]
fn linger_off_warns() {
    let world = healthy();
    set_checks(&world, |checks| checks.linger = Some(false));

    assert_warns(
        &world,
        "linger",
        &[
            "warn linger: linger is off, so Tools stop when you log out; run: loginctl enable-linger $USER",
        ],
    );
}

#[test]
fn linger_unknown_warns() {
    let world = healthy();
    set_checks(&world, |checks| checks.linger = None);

    assert_warns(
        &world,
        "linger",
        &["warn linger: could not tell whether linger is on"],
    );
}

#[test]
fn a_journal_that_is_not_persistent_or_readable_warns() {
    let world = healthy();
    set_checks(&world, |checks| checks.journal_persistent = Some(false));

    assert_warns(
        &world,
        "journal",
        &[
            "warn journal: the user journal isn't persistent or readable, so `forgeup logs` may miss lines",
        ],
    );
}

#[test]
fn a_service_manager_path_without_the_shims_warns() {
    let world = healthy();
    set_checks(&world, |checks| {
        checks.manager_path = Some(OsString::from("/usr/bin:/bin"));
    });
    let bin = world.forge_home.join("bin");

    assert_warns(
        &world,
        "manager-path",
        &[format!(
            "warn manager-path: the service manager's PATH lacks {0}; add `PATH={0}:$PATH` to ~/.config/environment.d/forge.conf",
            bin.display()
        )
        .as_str()],
    );
}

#[test]
fn a_shell_path_without_the_shims_warns() {
    let world = healthy();
    let environment = Environment {
        path: Some(OsString::from("/usr/bin:/bin")),
        ..world.environment()
    };

    let out = world.forgeup_in(&environment, &["doctor"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        lines(&out.stdout, "shell-path"),
        [format!(
            "warn shell-path: PATH lacks {}, so the Tool Shims aren't found",
            world.forge_home.join("bin").display()
        )]
    );
}

const OLD: &str = "0.3.0+0123456789ab";
const NEW: &str = "0.4.0+0123456789ab";

/// Installs two `fixture` builds and pins `default` to NEW, so OLD is `.previous`.
fn pinned(world: &World) {
    world.install(&world.tool("old", "fixture", "0.3.0", false));
    world.install(&world.tool("new", "fixture", "0.4.0", false));
    for key in [OLD, NEW] {
        let out = world.forgeup(&["pin", "fixture", key]);
        assert_eq!(out.code, 0, "{out:?}");
    }
    let home = forgeup::ForgeHome::at(world.forge_home.clone());
    forgeup::write_shim(&home, &tool("fixture")).unwrap();
}

fn tool(name: &str) -> forge_tool_contract::ToolName {
    forge_tool_contract::ToolName::new(name).unwrap()
}

fn remove_build(world: &World, key: &str) {
    fs::remove_dir_all(world.forge_home.join("tools/fixture").join(key)).unwrap();
}

/// Every path under `dir` with its kind, size and link target, to show nothing changed.
fn snapshot(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let link = fs::read_link(&path).ok();
            found.push(format!(
                "{} {:?} {} {link:?}",
                path.display(),
                meta.file_type(),
                meta.len()
            ));
            if meta.is_dir() {
                stack.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn a_pinned_setup_with_its_shim_and_template_is_all_ok() {
    let world = healthy();
    pinned(&world);

    let out = doctor(&world);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        out.stdout.lines().count(),
        graded(&out.stdout, "ok").len(),
        "{out:?}"
    );
}

#[test]
fn a_pin_to_a_removed_key_fails_and_exits_1() {
    let world = healthy();
    pinned(&world);
    remove_build(&world, NEW);

    let out = doctor(&world);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        lines(&out.stdout, "pins"),
        [format!(
            "fail pins: forge-fixture in default is pinned to {NEW}, which is not installed; run: forgeup pin fixture <key>"
        )]
    );
    assert_eq!(out.stderr, "forgeup: 1 doctor check failed\n");
}

#[test]
fn a_previous_pin_to_a_removed_key_warns() {
    let world = healthy();
    pinned(&world);
    remove_build(&world, OLD);

    assert_warns(
        &world,
        "previous",
        &[format!("warn previous: forge-fixture.previous in default points at {OLD}, which is not installed, so rollback can't use it").as_str()],
    );
}

#[test]
fn data_without_a_pin_warns() {
    let world = healthy();
    fs::create_dir_all(world.forge_home.join("profiles/lab/fixture")).unwrap();

    assert_warns(
        &world,
        "data",
        &[
            "warn data: Profile lab holds data for fixture but doesn't pin it; run: forgeup pin fixture <key> --profile lab",
        ],
    );
}

#[test]
fn stale_temp_files_warn() {
    let world = healthy();
    pinned(&world);
    let stale = world
        .forge_home
        .join("profiles/default/.forgeup-tmp-4242-0-forge-fixture");
    symlink("nowhere", &stale).unwrap();

    assert_warns(
        &world,
        "temp",
        &[format!(
            "warn temp: {} was left by a crashed run; the next mutating forgeup run removes it",
            stale.display()
        )
        .as_str()],
    );
}

#[test]
fn a_socket_path_over_107_bytes_fails() {
    let world = World::new().with_forge_home(&"h".repeat(40));
    set_checks(&world, |_| {});
    let profile = "p".repeat(32);
    pinned(&world);
    fs::create_dir_all(world.forge_home.join("profiles").join(&profile)).unwrap();
    let socket = world
        .forge_home
        .join("profiles")
        .join(&profile)
        .join("fixture/fixture.sock");
    assert!(socket.as_os_str().len() > 107, "{}", socket.display());

    let out = doctor(&world);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        lines(&out.stdout, "sockets"),
        [format!(
            "fail sockets: the socket path {} is {} bytes, over the limit of 107; choose a shorter FORGE_HOME or Profile name",
            socket.display(),
            socket.as_os_str().len()
        )]
    );
}

#[test]
fn another_forge_tool_earlier_on_the_shell_path_warns() {
    let world = healthy();
    pinned(&world);
    let earlier = world.dir().join("earlier");
    fs::create_dir(&earlier).unwrap();
    world.script("x", "forge-fixture", "exit 0\n");
    fs::copy(
        world.dir().join("build/x/forge-fixture"),
        earlier.join("forge-fixture"),
    )
    .unwrap();
    let environment = Environment {
        path: Some(OsString::from(format!(
            "{}:{}/bin",
            earlier.display(),
            world.forge_home.display()
        ))),
        ..world.environment()
    };

    let out = world.forgeup_in(&environment, &["doctor"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        lines(&out.stdout, "shell-path"),
        [format!(
            "warn shell-path: {} comes before the shim {} on PATH",
            earlier.join("forge-fixture").display(),
            world.forge_home.join("bin/forge-fixture").display()
        )]
    );
}

#[test]
fn doctor_changes_nothing_on_disk_and_makes_no_seam_calls() {
    let world = healthy();
    pinned(&world);
    remove_build(&world, OLD);
    fs::create_dir_all(world.forge_home.join("profiles/lab/fixture")).unwrap();
    symlink(
        "nowhere",
        world.forge_home.join("bin/.forgeup-tmp-4242-0-x"),
    )
    .unwrap();
    let before = snapshot(world.dir());
    let calls = world.fake.calls();

    let plain = doctor(&world);
    let json = world.forgeup_in(&environment(&world), &["doctor", "--json"]);

    assert_eq!(plain.code, 0, "{plain:?}");
    assert_eq!(json.code, 0, "{json:?}");
    assert_eq!(snapshot(world.dir()), before);
    assert_eq!(world.fake.calls(), calls);
}

/// Asserts doctor exits 1 and grades `check` with exactly `expected`.
fn assert_fails(world: &World, check: &str, expected: &[&str]) {
    let out = doctor(world);
    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(lines(&out.stdout, check), expected, "{out:?}");
}

fn template(world: &World, name: &str) -> String {
    world
        .forge_home
        .join("fake-units")
        .join(format!("forge-{name}@.service"))
        .display()
        .to_string()
}

#[test]
fn a_missing_shim_for_an_installed_tool_fails() {
    let world = healthy();
    pinned(&world);
    let shim = world.forge_home.join("bin/forge-fixture");
    fs::remove_file(&shim).unwrap();

    assert_fails(
        &world,
        "shims",
        &[format!(
            "fail shims: fixture is installed but its shim {} is missing; installing a new build of fixture writes it again",
            shim.display()
        )
        .as_str()],
    );
}

#[test]
fn a_shim_left_for_a_tool_with_nothing_installed_fails() {
    let world = healthy();
    pinned(&world);
    let home = forgeup::ForgeHome::at(world.forge_home.clone());
    forgeup::write_shim(&home, &tool("gone")).unwrap();

    assert_fails(
        &world,
        "shims",
        &[format!(
            "fail shims: {} is left for gone, which has nothing installed",
            world.forge_home.join("bin/forge-gone").display()
        )
        .as_str()],
    );
}

#[test]
fn a_missing_template_for_an_installed_tool_fails() {
    let world = healthy();
    pinned(&world);
    world.fake.set_template(&tool("fixture"), None);

    assert_fails(
        &world,
        "units",
        &[
            "fail units: fixture is installed but its template forge-fixture@.service is missing; installing a new build of fixture writes it again",
        ],
    );
}

#[test]
fn a_template_left_for_a_tool_with_nothing_installed_fails() {
    let world = healthy();
    pinned(&world);
    world
        .fake
        .set_template(&tool("gone"), Some(TemplateOwner::ThisHome));

    assert_fails(
        &world,
        "units",
        &[format!(
            "fail units: {} is left for gone, which has nothing installed",
            template(&world, "gone")
        )
        .as_str()],
    );
}

#[test]
fn a_unit_another_forge_home_owns_fails_for_an_installed_tool_only() {
    let world = healthy();
    pinned(&world);
    world
        .fake
        .owned_by_other_home(&tool("fixture"), "/elsewhere".into());
    world
        .fake
        .owned_by_other_home(&tool("theirs"), "/elsewhere".into());

    assert_fails(
        &world,
        "units",
        &[format!(
            "fail units: {} belongs to Forge Home /elsewhere, so fixture can't run as a service from this one",
            template(&world, "fixture")
        )
        .as_str()],
    );
}

#[test]
fn a_foreign_template_for_an_installed_tool_fails() {
    let world = healthy();
    pinned(&world);
    world
        .fake
        .set_template(&tool("fixture"), Some(TemplateOwner::Foreign));

    assert_fails(
        &world,
        "units",
        &[format!(
            "fail units: {} was not written by forgeup, so fixture can't run as a service",
            template(&world, "fixture")
        )
        .as_str()],
    );
}

#[test]
fn json_gives_check_grade_and_detail_for_every_check() {
    let world = healthy();
    pinned(&world);
    remove_build(&world, OLD);
    let bin = world.forge_home.join("bin");

    let out = world.forgeup_in(&environment(&world), &["doctor", "--json"]);

    assert_eq!(out.code, 0, "{out:?}");
    let found: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
    let ok = |check: &str, detail: String| json!({"check": check, "grade": "ok", "detail": detail});
    assert_eq!(
        found,
        json!([
            ok("systemd", "systemd is init".into()),
            ok("linger", "linger is on".into()),
            ok("journal", "the user journal is persistent and readable".into()),
            ok("manager-path", format!("the service manager's PATH has {}", bin.display())),
            ok("shell-path", format!("PATH has {}", bin.display())),
            ok("pins", "every pin points at an installed build".into()),
            {"check": "previous", "grade": "warn", "detail": format!(
                "forge-fixture.previous in default points at {OLD}, which is not installed, so rollback can't use it")},
            ok("data", "every Tool's data has a pin".into()),
            ok("sockets", "every socket path is within the limit".into()),
            ok("shims", "every installed Tool has its shim, and no other is left".into()),
            ok("temp", "no temp files left by a crashed run".into()),
            ok("units", "every installed Tool has its template, and no other is left".into()),
        ])
    );
}

#[test]
fn json_still_exits_1_on_a_failure() {
    let world = healthy();
    pinned(&world);
    remove_build(&world, NEW);

    let out = world.forgeup_in(&environment(&world), &["doctor", "--json"]);

    assert_eq!(out.code, 1, "{out:?}");
    let found: Vec<serde_json::Value> = serde_json::from_str(&out.stdout).unwrap();
    assert!(
        found
            .iter()
            .any(|row| row["check"] == "pins" && row["grade"] == "fail"),
        "{found:?}"
    );
}
