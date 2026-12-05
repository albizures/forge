//! Forge Home: where it is, which paths forgeup refuses to write, and the lock.
mod support;

use forgeup::Environment;
use std::{fs, io::Write};
use support::world::World;

#[test]
fn forge_home_defaults_to_home_local_share_forge() {
    let world = World::new();
    let environment = Environment {
        forge_home: None,
        ..world.environment()
    };
    let binary = world.tool("a", "fixture", "0.3.0", false);

    let out = world.forgeup_in(&environment, &["install", binary.to_str().unwrap()]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        world
            .dir()
            .join("user/.local/share/forge/tools/fixture/0.3.0+0123456789ab")
            .is_dir()
    );
}

#[test]
fn a_relative_forge_home_is_refused() {
    let world = World::new();
    let environment = Environment {
        forge_home: Some("relative/forge".into()),
        ..world.environment()
    };
    let binary = world.tool("a", "fixture", "0.3.0", false);

    for args in [vec!["install", binary.to_str().unwrap()], vec!["list"]] {
        let out = world.forgeup_in(&environment, &args);
        assert_eq!(out.code, 1, "{args:?}: {out:?}");
        assert_eq!(
            out.stderr,
            "forgeup: FORGE_HOME is relative/forge, a relative path; it must be absolute\n"
        );
    }
}

#[test]
fn a_forge_home_unsafe_to_write_is_refused_before_anything_is_written() {
    for bad in ["%", "$", "\"", "\\", "'", " ", "\t", "\u{1}"] {
        let world = World::new().with_forge_home(&format!("forge{bad}home"));
        let binary = world.tool("a", "fixture", "0.3.0", false);

        let out = world.forgeup(&["install", binary.to_str().unwrap()]);

        assert_eq!(out.code, 1, "{bad:?}: {out:?}");
        assert!(
            out.stderr
                .contains(&format!("holds {:?}", bad.chars().next().unwrap())),
            "{bad:?}: {}",
            out.stderr
        );
        assert!(!world.forge_home.exists(), "{bad:?}");
        assert_eq!(world.fake.calls(), []);
    }
}

/// Holds `forgeup.lock` as another forgeup would, with `pid` written in.
fn hold_lock(world: &World, pid: &str) -> fs::File {
    fs::create_dir_all(&world.forge_home).unwrap();
    let mut file = fs::File::create(world.forge_home.join("forgeup.lock")).unwrap();
    file.lock().unwrap();
    writeln!(file, "{pid}").unwrap();
    file
}

#[test]
fn a_second_mutating_run_fails_at_once_naming_the_first_ones_pid() {
    let world = World::new();
    let _held = hold_lock(&world, "4242");
    let binary = world.tool("a", "fixture", "0.3.0", false);

    let out = world.forgeup(&["install", binary.to_str().unwrap()]);

    assert_eq!(out.code, 1, "{out:?}");
    assert_eq!(
        out.stderr,
        "forgeup: another forgeup is running (pid 4242)\n"
    );
    assert!(!world.forge_home.join("tools").exists());
    assert_eq!(world.fake.calls(), []);
}

#[test]
fn a_read_only_command_runs_while_the_lock_is_held() {
    let world = World::new();
    world.install(&world.tool("a", "fixture", "0.3.0", false));
    let _held = hold_lock(&world, "4242");

    let out = world.forgeup(&["list"]);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(out.stdout.contains("0.3.0+0123456789ab"), "{}", out.stdout);
}

#[test]
fn a_mutating_run_writes_its_pid_and_removes_a_crashed_runs_temp_files() {
    let world = World::new();
    let leftovers = [
        world.forge_home.join(".forgeup-tmp-1-0-x"),
        world.forge_home.join("bin/.forgeup-tmp-1-1-forge-fixture"),
        world
            .forge_home
            .join("tools/fixture/.forgeup-tmp-1-2-0.1.0+0123456789ab"),
        world
            .forge_home
            .join("profiles/default/.forgeup-tmp-1-3-forge-fixture"),
    ];
    for leftover in &leftovers {
        fs::create_dir_all(leftover.parent().unwrap()).unwrap();
    }
    fs::write(&leftovers[0], "").unwrap();
    fs::write(&leftovers[1], "").unwrap();
    fs::create_dir(&leftovers[2]).unwrap();
    fs::write(leftovers[2].join("forge-fixture"), "").unwrap();
    std::os::unix::fs::symlink("../../tools/x", &leftovers[3]).unwrap();

    world.install(&world.tool("a", "fixture", "0.3.0", false));

    for leftover in &leftovers {
        assert!(
            fs::symlink_metadata(leftover).is_err(),
            "{}",
            leftover.display()
        );
    }
    assert_eq!(
        fs::read_to_string(world.forge_home.join("forgeup.lock")).unwrap(),
        format!("{}\n", std::process::id())
    );
}
