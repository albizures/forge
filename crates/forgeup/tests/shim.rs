//! The Tool Shim, run through `sh` against a temp Forge Home with stand-in builds that print
//! their environment and arguments.
mod support;

use forge_tool_contract::ToolName;
use forgeup::{ForgeHome, write_shim};
use std::{path::PathBuf, process::Command};
use support::world::{self as stand_ins, World};

/// A World with two builds of the fixture Tool installed, each printing which build it is, and
/// its shim written.
struct Shimmed {
    world: World,
}

/// What one shim run printed and returned.
#[derive(Debug)]
struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Shimmed {
    fn new() -> Self {
        let world = World::new();
        for (label, version) in [("old", "0.3.0"), ("new", "0.4.0")] {
            let build = world.script(
                label,
                "forge-fixture",
                &format!(
                    "if [ \"$1 $2\" = \"contract identity\" ]; then\n\
                     echo '{}'\nexit 0\nfi\n\
                     echo \"build={label}\"\n\
                     echo \"dir=${{FORGE_FIXTURE_DIR-unset}}\"\n\
                     echo \"profile=${{FORGE_PROFILE-unset}}\"\n\
                     echo \"home=${{FORGE_HOME-unset}}\"\n\
                     for arg in \"$@\"; do echo \"arg=$arg\"; done\n",
                    stand_ins::identity("fixture", version, false)
                ),
            );
            world.install(&build);
        }
        write_shim(
            &ForgeHome::at(world.forge_home.clone()),
            &ToolName::new("fixture").unwrap(),
        )
        .unwrap();
        Self { world }
    }

    fn pin(&self, key: &str, profile: &str) {
        let out = self
            .world
            .forgeup(&["pin", "fixture", key, "--profile", profile]);
        assert_eq!(out.code, 0, "{out:?}");
    }

    fn profile_dir(&self, profile: &str) -> PathBuf {
        self.world.forge_home.join("profiles").join(profile)
    }

    /// Runs `sh <shim> args` with only `PATH` and `env` set.
    fn run(&self, env: &[(&str, &str)], args: &[&str]) -> Ran {
        let output = Command::new("sh")
            .arg(self.world.forge_home.join("bin/forge-fixture"))
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(env.iter().copied())
            .output()
            .unwrap();
        Ran {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

#[test]
fn the_pinned_build_runs_with_its_dir_set_overriding_an_inherited_one() {
    let shimmed = Shimmed::new();
    shimmed.pin("0.4", "default");
    let home = shimmed.world.forge_home.to_str().unwrap();

    let ran = shimmed.run(
        &[("FORGE_FIXTURE_DIR", "/elsewhere"), ("FORGE_HOME", home)],
        &["status"],
    );

    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(
        ran.stdout,
        format!(
            "build=new\ndir={}\nprofile=unset\nhome={home}\narg=status\n",
            shimmed.profile_dir("default").join("fixture").display()
        )
    );
    assert_eq!(ran.stderr, "");
}

#[test]
fn forge_profile_selects_the_profile_and_empty_means_default() {
    let shimmed = Shimmed::new();
    shimmed.pin("0.4", "default");
    std::fs::create_dir(shimmed.profile_dir("work")).unwrap();
    shimmed.pin("0.3", "work");

    let work = shimmed.run(&[("FORGE_PROFILE", "work")], &[]);
    let empty = shimmed.run(&[("FORGE_PROFILE", "")], &[]);

    assert_eq!(
        work.stdout,
        format!(
            "build=old\ndir={}\nprofile=work\nhome=unset\n",
            shimmed.profile_dir("work").join("fixture").display()
        ),
        "{work:?}"
    );
    assert_eq!(
        empty.stdout,
        format!(
            "build=new\ndir={}\nprofile=\nhome=unset\n",
            shimmed.profile_dir("default").join("fixture").display()
        ),
        "{empty:?}"
    );
}

#[test]
fn a_missing_tool_or_profile_gives_one_line_and_exit_127() {
    let shimmed = Shimmed::new();
    std::fs::create_dir_all(shimmed.profile_dir("empty")).unwrap();
    let line = |profile: &str| {
        format!(
            "forge-fixture: Profile {profile} does not contain fixture; \
             run: forgeup pin fixture <key> --profile {profile}\n"
        )
    };

    for (env, profile) in [
        (vec![], "default"),
        (vec![("FORGE_PROFILE", "empty")], "empty"),
        (vec![("FORGE_PROFILE", "absent")], "absent"),
    ] {
        let ran = shimmed.run(&env, &["status"]);

        assert_eq!(ran.code, Some(127), "{profile}: {ran:?}");
        assert_eq!(ran.stdout, "", "{profile}");
        assert_eq!(ran.stderr, line(profile), "{profile}");
    }
}

#[test]
fn an_invalid_forge_profile_counts_as_a_missing_profile() {
    let shimmed = Shimmed::new();
    shimmed.pin("0.4", "default");
    // Names that would reach a real link if the shim didn't check them.
    std::fs::create_dir_all(shimmed.world.forge_home.join("profiles/Work")).unwrap();
    std::os::unix::fs::symlink(
        "../default/forge-fixture",
        shimmed.world.forge_home.join("profiles/Work/forge-fixture"),
    )
    .unwrap();
    let long = "p".repeat(33);
    std::fs::create_dir_all(shimmed.profile_dir(&long)).unwrap();
    std::os::unix::fs::symlink(
        "../default/forge-fixture",
        shimmed.profile_dir(&long).join("forge-fixture"),
    )
    .unwrap();

    for bad in ["Work", "../profiles/default", "1st", long.as_str()] {
        let ran = shimmed.run(&[("FORGE_PROFILE", bad)], &[]);

        assert_eq!(ran.code, Some(127), "{bad}: {ran:?}");
        assert_eq!(ran.stdout, "", "{bad}");
        assert_eq!(ran.stderr.lines().count(), 1, "{bad}: {ran:?}");
        assert!(
            ran.stderr
                .contains(&format!("Profile {bad} does not contain fixture")),
            "{bad}: {ran:?}"
        );
    }
}

#[test]
fn a_different_forge_home_is_refused_with_exit_1() {
    let shimmed = Shimmed::new();
    shimmed.pin("0.4", "default");
    let home = shimmed.world.forge_home.display().to_string();

    let ran = shimmed.run(&[("FORGE_HOME", "/other/forge")], &[]);

    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert_eq!(ran.stdout, "");
    assert_eq!(
        ran.stderr,
        format!(
            "forge-fixture: FORGE_HOME is /other/forge, but this shim belongs to Forge Home {home}\n"
        )
    );
}

#[test]
fn all_arguments_are_passed_through_unchanged() {
    let shimmed = Shimmed::new();
    shimmed.pin("0.4", "default");

    let ran = shimmed.run(&[], &["two words", "", "*", "--flag=$HOME", "-n"]);

    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(
        ran.stdout
            .ends_with("arg=two words\narg=\narg=*\narg=--flag=$HOME\narg=-n\n"),
        "{ran:?}"
    );
}
