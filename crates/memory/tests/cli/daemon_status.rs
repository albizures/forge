//! `forge-memory daemon status`: which daemon runs, since when and where.
use crate::support::{World, short};
use forge_memory::{Build, Clock, Daemon, DaemonConfig, Limits};
use serde_json::json;
use std::time::{Duration, UNIX_EPOCH};

fn build(commit: &str, version: &str) -> Build {
    Build {
        commit: commit.into(),
        version: version.into(),
        ..Build::current()
    }
}

#[test]
fn it_shows_both_builds_the_uptime_and_the_directory() {
    let mut world = World::without_daemon();
    world.start_build(Limits::default(), build("bbbbbbbbbbbb", "0.2.0"));
    let cli = build("aaaaaaaaaaaa", "0.1.0");
    let shown = world
        .person()
        .run_build(short(), cli.clone(), &["daemon", "status"])
        .ok();
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "cli     0.1.0  aaaaaaa  protocol 1  schema 1");
    let start = "daemon  0.2.0  bbbbbbb  protocol 1  schema 1  up ";
    let rest = lines[1].strip_prefix(start).unwrap();
    let (uptime, directory) = rest.split_once("  ").unwrap();
    assert!(
        uptime.strip_suffix('s').unwrap().parse::<u8>().unwrap() < 60,
        "{uptime}"
    );
    assert_eq!(directory, world.daemon_directory().to_str().unwrap());
    assert_eq!(lines.len(), 2);

    let ran = world
        .person()
        .run_build(short(), cli, &["daemon", "status", "--json"]);
    let mut status: serde_json::Value = serde_json::from_str(&ran.ok()).unwrap();
    let daemon = status["daemon"].as_object_mut().unwrap();
    assert!(daemon.remove("started").unwrap().as_i64().unwrap() > 0);
    assert!(daemon.remove("uptime_seconds").unwrap().as_i64().unwrap() < 60);
    let dirty = Build::current().dirty;
    assert_eq!(
        status,
        json!({
            "cli": {"version": "0.1.0", "commit": "aaaaaaaaaaaa", "dirty": dirty, "protocol": 1, "schema": 1},
            "daemon": {
                "build": {"version": "0.2.0", "commit": "bbbbbbbbbbbb", "dirty": dirty, "protocol": 1, "schema": 1},
                "directory": world.daemon_directory().to_str().unwrap(),
            },
        })
    );
}

#[test]
fn the_daemon_reads_the_time_from_the_clock_its_config_gives() {
    let mut world = World::without_daemon();
    world.start_at(Clock::new(|| {
        UNIX_EPOCH + Duration::from_millis(1_797_163_318_098)
    }));
    let status = world.person().json(&["daemon", "status"]);
    assert_eq!(status["daemon"]["started"], 1_797_163_318_098_i64);
}

#[test]
fn a_clock_before_1970_is_an_error_and_not_the_time_0() {
    let world = World::without_daemon();
    let refused = Daemon::start(DaemonConfig {
        directory: world.daemon_directory(),
        limits: short(),
        build: Build::current(),
        clock: Clock::new(|| UNIX_EPOCH - Duration::from_millis(1)),
    })
    .err()
    .expect("a refusal");
    assert!(refused.to_string().starts_with("unknown: "), "{refused}");
}
