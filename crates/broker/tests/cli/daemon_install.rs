//! `forge-broker daemon install`: the systemd user service, with a fake `systemctl`.
use crate::support::{Systemctl, World};
use std::{fs, path::PathBuf};

fn unit(world: &World) -> PathBuf {
    world.root().join(".config/systemd/user/broker.service")
}

/// Everything in the unit's directory.
fn files(world: &World) -> Vec<String> {
    let Ok(entries) = fs::read_dir(unit(world).parent().unwrap()) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{files, unit};
    use crate::support::{Systemctl, World};
    use std::{fs, os::unix::fs::symlink, path::Path};

    const INSTALL: &[&str] = &["daemon", "install"];

    #[test]
    fn it_writes_a_unit_and_enables_and_starts_it() {
        let world = World::without_daemon();
        let systemctl = Systemctl::in_world(&world);
        let said = world.person().run(INSTALL).ok();
        assert_eq!(
            said,
            "installed: ~/.config/systemd/user/broker.service, enabled and started.\n\
             It starts at boot if lingering is on for this user (loginctl enable-linger), else at login.\n\
             next: forge-broker daemon status\n"
        );
        assert_eq!(
            systemctl.calls(),
            [
                "[--user][daemon-reload]",
                "[--user][enable][--now][broker.service]"
            ]
        );
        assert_eq!(files(&world), ["broker.service"]);

        let text = fs::read_to_string(unit(&world)).unwrap();
        let has = |line: &str| text.lines().any(|found| found == line);
        let start = format!(
            "ExecStart=\"{}\" daemon run",
            env!("CARGO_BIN_EXE_forge-broker")
        );
        assert!(Path::new(env!("CARGO_BIN_EXE_forge-broker")).is_absolute());
        for line in [
            start.as_str(),
            "[Unit]",
            "[Service]",
            "[Install]",
            "WantedBy=default.target",
            "Restart=on-failure",
            // What a daemon whose migration failed exits with.
            "RestartPreventExitStatus=8",
        ] {
            assert!(has(line), "no {line} in: {text}");
        }
        for activation in ["Socket", "Listen", "Also=", "FileDescriptor"] {
            assert!(!text.contains(activation), "{activation} in: {text}");
        }
    }

    #[test]
    fn rerunning_it_repairs_an_unfinished_install_and_replaces_its_own_unit() {
        let world = World::without_daemon();
        let systemctl = Systemctl::in_world(&world);
        systemctl.answer("echo no bus >&2\nexit 1");
        let failed = world.person().run(INSTALL).failed(1);
        assert_eq!(
            failed,
            "failed: the unit is written, but systemctl --user daemon-reload failed (exit status: 1: no bus).\n\
             next: run forge-broker daemon install again once that is solved; it is safe to rerun.\n"
        );
        let first = fs::read_to_string(unit(&world)).unwrap();

        systemctl.answer("exit 0");
        world.person().run(INSTALL).ok();
        assert_eq!(fs::read_to_string(unit(&world)).unwrap(), first);

        // As another version of the broker may have left it.
        let marker = first.lines().next().unwrap();
        fs::write(
            unit(&world),
            format!("{marker}\n[Service]\nExecStart=/old\n"),
        )
        .unwrap();
        let said = world.person().run(INSTALL).ok();
        assert!(
            said.ends_with("next: forge-broker daemon restart, if it was already running\n"),
            "{said}"
        );
        assert_eq!(fs::read_to_string(unit(&world)).unwrap(), first);
        assert_eq!(files(&world), ["broker.service"]);
        assert_eq!(systemctl.calls().len(), 5);
    }

    #[test]
    fn a_unit_it_did_not_write_is_left_alone() {
        let world = World::without_daemon();
        let systemctl = Systemctl::in_world(&world);
        world.person().run(INSTALL).ok();
        let ours = fs::read_to_string(unit(&world)).unwrap();
        fs::remove_file(unit(&world)).unwrap();
        let before = systemctl.calls();
        let refused = |what: &str| {
            let refused = world.person().run(INSTALL).failed(1);
            assert_eq!(
                refused,
                "refused: ~/.config/systemd/user/broker.service was not written by forge-broker daemon install. \
                 Nothing was changed.\n\
                 next: move it away, then run forge-broker daemon install again.\n",
                "{what}"
            );
            assert_eq!(systemctl.calls(), before, "{what}");
            assert_eq!(files(&world), ["broker.service"], "{what}");
        };

        let foreign = ["", "[Service]\nExecStart=/other\n", &format!("\n{ours}")];
        for text in foreign {
            fs::write(unit(&world), text).unwrap();
            refused(text);
            assert_eq!(fs::read_to_string(unit(&world)).unwrap(), text);
        }
        fs::write(unit(&world), b"\xff\xfe").unwrap();
        refused("not text");
        assert_eq!(fs::read(unit(&world)).unwrap(), b"\xff\xfe");
        fs::remove_file(unit(&world)).unwrap();

        // Masked, or kept elsewhere: writing would replace the link or its target.
        let elsewhere = world.root().join("elsewhere");
        fs::write(&elsewhere, &ours).unwrap();
        for target in [Path::new("/dev/null"), &elsewhere, Path::new("/nowhere")] {
            symlink(target, unit(&world)).unwrap();
            refused("a link");
            assert_eq!(fs::read_link(unit(&world)).unwrap(), target);
            fs::remove_file(unit(&world)).unwrap();
        }
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), ours);
        fs::create_dir(unit(&world)).unwrap();
        refused("a directory");
    }

    #[test]
    fn without_a_systemctl_on_the_path_none_is_run() {
        let world = World::without_daemon();
        let empty = world.person();
        let callers = [
            ("empty", empty.clone()),
            ("unset", empty.clone().without_env("PATH")),
            (
                "relative",
                empty.in_directory(world.root()).env("PATH", "bin:"),
            ),
        ];
        // Found only by a search relative to the working directory.
        let systemctl = Systemctl::in_world(&world);
        fs::rename(
            world.root().join("bin/systemctl"),
            world.root().join("systemctl"),
        )
        .unwrap();
        for (path, caller) in callers {
            let failed = caller.run(INSTALL).failed(1);
            assert!(
                failed.contains("systemctl is not on the PATH"),
                "{path}: {failed}"
            );
        }
        assert!(systemctl.calls().is_empty() && files(&world).is_empty());
    }

    #[test]
    fn systemctl_gets_the_callers_environment() {
        let world = World::without_daemon();
        let systemctl = Systemctl::in_world(&world);
        systemctl.answer("[ \"$XDG_RUNTIME_DIR\" = /run/user/fake ]");
        world
            .person()
            .env("XDG_RUNTIME_DIR", "/run/user/fake")
            .run(INSTALL)
            .ok();
    }
}

#[cfg(not(target_os = "linux"))]
#[test]
fn elsewhere_it_is_unsupported() {
    let world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    for command in ["install", "restart"] {
        let failed = world.person().run(&["daemon", command]).failed(6);
        assert!(failed.starts_with("unsupported: "), "{failed}");
    }
    assert!(systemctl.calls().is_empty() && files(&world).is_empty());
}

#[test]
fn agents_are_refused() {
    let world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    let agents = [
        world.claude("s1"),
        world.pi("s1"),
        world.person().env("AI_AGENT", "unfamiliar"),
        world.person().env("AI_AGENT", ""),
    ];
    for agent in agents {
        for command in ["install", "restart"] {
            assert_eq!(
                agent.run(&["daemon", command]).failed(1),
                format!(
                    "refused: AI_AGENT is set, and only the Operator may {command} the daemon.\n\
                     next: tell your user to run forge-broker daemon {command} in a shell of their own.\n"
                )
            );
        }
    }
    assert!(systemctl.calls().is_empty() && files(&world).is_empty());
}
