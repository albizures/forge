//! `forge-records daemon status`: which daemon runs, since when and where.
use crate::support::{World, build, short};
use forge_records_cli::Build;
use serde_json::json;

fn named(commit: &str, version: &str) -> Build {
    Build {
        commit: commit.into(),
        version: version.into(),
        ..build()
    }
}

#[test]
fn it_shows_both_builds_the_uptime_and_the_directory() {
    let mut world = World::without_daemon();
    world.start_build(named("bbbbbbbbbbbb", "0.2.0"));
    let cli = named("aaaaaaaaaaaa", "0.1.0");
    let shown = world
        .person()
        .run_build(short(), cli.clone(), &["daemon", "status"])
        .ok();
    let lines: Vec<&str> = shown.lines().collect();
    // Changed by "How do existing Records and skills move to default@1?" (issue 09): schema 3 pins
    // Records to a Scheme Version, and Record payloads changed shape, so the protocol is 3.
    assert_eq!(lines[0], "cli     0.1.0  aaaaaaa  protocol 3  schema 3");
    let start = "daemon  0.2.0  bbbbbbb  protocol 3  schema 3  up ";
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
    let dirty = build().dirty;
    assert_eq!(
        status,
        json!({
            "cli": {"version": "0.1.0", "commit": "aaaaaaaaaaaa", "dirty": dirty, "protocol": 3, "schema": 3},
            "daemon": {
                "build": {"version": "0.2.0", "commit": "bbbbbbbbbbbb", "dirty": dirty, "protocol": 3, "schema": 3},
                "directory": world.daemon_directory().to_str().unwrap(),
            },
        })
    );
}
