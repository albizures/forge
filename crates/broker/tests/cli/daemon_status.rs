//! `forge-broker daemon status`: what is running, or why nothing can be reached.
use crate::support::{World, short};
use forge_broker::{Build, Limits};
use std::{os::unix::net::UnixListener, time::Duration};

fn build(commit: &str, protocol: u32) -> Build {
    Build {
        commit: commit.into(),
        protocol,
        ..Build::current()
    }
}

#[test]
fn it_shows_both_builds_with_their_versions_the_directory_and_the_uptime_without_an_identity() {
    let mut world = World::without_daemon();
    let daemon = Build {
        version: "0.2.0".into(),
        ..build("bbbbbbbbbbbb", 2)
    };
    world.start_build(Limits::default(), daemon);
    let shown = world
        .person()
        .run_build(short(), build("aaaaaaaaaaaa", 2), &["daemon", "status"])
        .ok();
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "cli     0.1.0  aaaaaaa  protocol 2  schema 1");
    let (start, rest) =
        lines[1].split_at("daemon  0.2.0  bbbbbbb  protocol 2  schema 1  up ".len());
    assert_eq!(start, "daemon  0.2.0  bbbbbbb  protocol 2  schema 1  up ");
    let (uptime, directory) = rest.split_once("  ").unwrap();
    assert!(
        uptime.strip_suffix('s').unwrap().parse::<u8>().unwrap() < 60,
        "{uptime}"
    );
    assert_eq!(directory, world.daemon_directory().to_str().unwrap());
    assert_eq!(lines.len(), 2);

    // It is the same for an agent.
    world.claude("s1").run(&["daemon", "status"]).ok();
}

#[test]
fn an_unreachable_daemon_is_explained() {
    let world = World::without_daemon();
    let status =
        |caller: crate::support::Caller| caller.run_with(short(), &["daemon", "status"]).failed(6);
    let log = "next: forgeup logs broker, or the log of the supervisor that runs it\n";
    assert_eq!(
        status(world.person()),
        format!(
            "broker unavailable: no answer on ~/broker/broker.sock for 300ms. \
             There is no such socket, so no daemon runs there.\n{log}"
        )
    );

    std::fs::create_dir(world.daemon_directory()).unwrap();
    drop(UnixListener::bind(world.socket()).unwrap());
    let refused = status(world.person());
    assert!(
        refused.contains("The daemon that made this socket no longer runs."),
        "{refused}"
    );

    // An agent has no business in the log.
    let agent = status(world.claude("s1"));
    assert!(
        agent.ends_with("next: tell your user. Do not start a daemon.\n"),
        "{agent}"
    );

    std::fs::remove_file(world.socket()).unwrap();
    let silent = UnixListener::bind(world.socket()).unwrap();
    let limits = Limits {
        unavailable: Duration::ZERO,
        ..short()
    };
    let ran = world.person().run_with(limits, &["daemon", "status"]);
    drop(silent);
    assert!(ran.failed(6).contains("no answer on "));
}

#[test]
fn a_daemon_of_another_protocol_is_named_with_its_build() {
    let mut world = World::without_daemon();
    world.start_build(Limits::default(), build("bbbbbbbbbbbb", 2));
    let refused = world
        .person()
        .run_build(short(), build("aaaaaaaaaaaa", 3), &["daemon", "status"])
        .failed(6);
    assert_eq!(
        refused,
        "version mismatch: this broker is aaaaaaa (protocol 3), the daemon bbbbbbb (protocol 2).\n\
         next: tell your user to restart the daemon.\n"
    );
}
