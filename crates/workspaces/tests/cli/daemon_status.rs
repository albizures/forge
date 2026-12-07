//! `forge-workspaces daemon status`: which daemon runs, since when and where.
use crate::support::{World, short};
use forge_workspaces::{Build, Limits};
use serde_json::json;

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
