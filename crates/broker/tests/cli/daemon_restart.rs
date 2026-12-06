//! `forge-broker daemon restart`: the Operator's way to a daemon of this CLI's build.
#![cfg(target_os = "linux")]

use crate::support::{Ran, Systemctl, World, short};
use forge_broker::{Build, Limits};
use std::{thread, time::Duration};

const RESTART: &[&str] = &["daemon", "restart"];
const OURS: &str = "aaaaaaaaaaaa";
const THEIRS: &str = "bbbbbbbbbbbb";

fn build(commit: &str, protocol: u32) -> Build {
    Build {
        commit: commit.into(),
        protocol,
        ..Build::current()
    }
}

/// Enough for a fake `systemctl`, and little enough to wait out.
fn limits() -> Limits {
    Limits {
        service: Duration::from_secs(3),
        ..Limits::default()
    }
}

fn restart(world: &World, limits: Limits, commit: &str) -> Ran {
    world.person().run_build(limits, build(commit, 1), RESTART)
}

#[test]
fn it_waits_for_a_daemon_of_its_own_commit() {
    assert_eq!(Limits::default().service, Duration::from_secs(30));
    let mut world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    // What an upgrade finds: another protocol, which is no reason to give up.
    world.start_build(Limits::default(), build(THEIRS, 2));
    let person = world.person();
    thread::scope(|scope| {
        let restarting =
            scope.spawn(|| person.run_build(Limits::default(), build(OURS, 1), RESTART));
        systemctl.wait_for_calls(1);
        world.stop();
        world.start_build(Limits::default(), build(OURS, 1));
        let said = restarting.join().unwrap().ok();
        assert!(
            said.starts_with("restarted\ndaemon  0.1.0  aaaaaaa  protocol 1  schema 1  up "),
            "{said}"
        );
    });
    assert_eq!(systemctl.calls(), ["[--user][restart][broker.service]"]);
}

#[test]
fn the_real_binary_reaches_a_daemon_of_its_own_build() {
    let mut world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    let person = world.person();
    thread::scope(|scope| {
        let restarting = scope.spawn(|| person.run(RESTART));
        systemctl.wait_for_calls(1);
        world.start(Limits::default());
        restarting.join().unwrap().ok();
    });
}

const JOURNAL: &str = "\nnext: journalctl --user -u broker\n";
const START: &str = "failed: no daemon of commit aaaaaaa answered within 3s of the restart. ";

#[test]
fn no_daemon_is_a_failure_that_names_the_journal() {
    let world = World::without_daemon();
    Systemctl::in_world(&world);
    let failed = restart(&world, limits(), OURS).failed(1);
    assert!(failed.starts_with(START), "{failed}");
    assert!(failed.contains("no such socket"), "{failed}");
    assert!(failed.ends_with(JOURNAL), "{failed}");
}

#[test]
fn a_daemon_of_another_commit_is_a_failure() {
    let mut world = World::without_daemon();
    Systemctl::in_world(&world);
    // Started by the restart, as a binary that was not replaced would be.
    world.answer_restart_with(build(THEIRS, 1), |failed| {
        assert_eq!(failed, format!("{START}The daemon is bbbbbbb.{JOURNAL}"));
    });
}

#[test]
fn a_daemon_of_another_protocol_is_a_failure() {
    let mut world = World::without_daemon();
    Systemctl::in_world(&world);
    world.answer_restart_with(build(THEIRS, 2), |failed| {
        assert!(failed.starts_with(START), "{failed}");
        assert!(
            failed.contains("the daemon bbbbbbb (protocol 2)"),
            "{failed}"
        );
        assert!(failed.ends_with(JOURNAL), "{failed}");
    });
}

impl World {
    /// Restarts with a daemon that `systemctl` had nothing to do with.
    fn answer_restart_with(&mut self, build: Build, check: impl FnOnce(String)) {
        self.start_build(Limits::default(), build);
        check(restart(self, limits(), OURS).failed(1));
        self.stop();
    }
}

#[test]
fn a_daemon_that_was_not_restarted_does_not_count() {
    let mut world = World::without_daemon();
    Systemctl::in_world(&world);
    world.answer_restart_with(build(OURS, 1), |failed| {
        assert!(
            failed.contains("The daemon that answers was started before."),
            "{failed}"
        );
    });
}

#[test]
fn a_failing_systemctl_is_reported() {
    let world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    systemctl.answer("echo 'Unit broker.service not found.' >&2\nexit 5");
    assert_eq!(
        restart(&world, limits(), OURS).failed(1),
        "failed: systemctl --user restart broker.service failed \
         (exit status: 5: Unit broker.service not found.).\n\
         next: journalctl --user -u broker\n"
    );
    // It is not waited for without end.
    systemctl.answer("while :; do :; done");
    let short = Limits {
        service: Duration::from_millis(400),
        ..limits()
    };
    assert_eq!(
        restart(&world, short, OURS).failed(1),
        "failed: systemctl --user restart broker.service did not finish within 400ms.\n\
         next: journalctl --user -u broker\n"
    );
}

#[test]
fn a_build_of_unknown_commit_restarts_nothing() {
    let mut world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    world.start_build(Limits::default(), build("unknown", 1));
    assert_eq!(
        restart(&world, limits(), "unknown").failed(1),
        "refused: this broker was built without its commit, so it cannot tell its own daemon. \
         Nothing was restarted.\n\
         next: install it from a Git checkout.\n"
    );
    assert!(systemctl.calls().is_empty());
}

#[test]
fn no_systemctl_is_no_restart() {
    let world = World::new();
    let refused = restart(&world, limits(), OURS).failed(1);
    assert!(
        refused.starts_with("refused: systemctl is not on the PATH."),
        "{refused}"
    );
}

#[test]
fn no_other_command_starts_a_daemon() {
    let world = World::without_daemon();
    let systemctl = Systemctl::in_world(&world);
    std::fs::write(world.root().join("work/text"), "Fix it.").unwrap();
    for args in [
        &["guide"][..],
        &["register"],
        &["agents"],
        &["send", "planner"],
        &["inbox"],
        &["read", "c1"],
        &["wait", "--timeout", "1s"],
        &["spawn", "claude", "--skip-trust-check", "--file", "text"],
        &["instructions"],
        &["daemon", "status"],
        &["--version"],
    ] {
        let agent = world.claude("s1").in_herdr(&world.herdr_socket());
        agent
            .env("HERDR_WORKSPACE_ID", "w1")
            .run_with(short(), args);
        world.person().run_with(short(), args);
    }
    assert!(systemctl.calls().is_empty());
    assert!(!world.daemon_directory().exists());
}
