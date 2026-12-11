//! Observing headless Agents on the host when asked, and stopping them.
use crate::support::World;
use forge_crew::Limits;
use serde_json::Value;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn headless(label: &str) -> Vec<&str> {
    vec![
        "start",
        "claude",
        "--label",
        label,
        "--terminal",
        "headless",
    ]
}

#[test]
fn an_agent_that_has_ended_is_shown_as_ended_when_next_asked() {
    let world = World::new();
    world
        .person()
        .env("FAKE_KIND_CUE", "say-exit:0")
        .run(&headless("brief"))
        .ok();
    let shown: Value = world.person().json(&["show", "brief"]);
    assert_eq!(shown["start"]["state"], "ended");
    assert!(shown["start"]["ended_at"].is_i64());
    assert_eq!(
        world.person().json(&["agents"]),
        serde_json::json!({"agents": []})
    );
    let all: Value = world.person().json(&["agents", "--all"]);
    assert_eq!(all["agents"][0]["state"], "ended");
}

#[test]
fn nothing_changes_between_the_agent_ending_and_the_next_look() {
    let world = World::new();
    world.person().run(&headless("quiet")).ok();
    let record = world.record("s1");
    record.end();
    let database = world.daemon_directory().join("crew.sqlite3");
    let before = std::fs::read(&database).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(std::fs::read(&database).unwrap(), before);
    let asked = now();

    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");
    assert!(shown["start"]["ended_at"].as_i64().unwrap() >= asked);
    assert_ne!(std::fs::read(&database).unwrap(), before);
    let text = world.person().run(&["show", "quiet"]).ok();
    assert!(text.starts_with("s1 ended\n"), "{text}");
}

/// Milliseconds since the Unix epoch, as crew records times.
fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_millis()).unwrap()
}

#[test]
fn stop_ends_the_process_group_and_records_it_stopped() {
    let world = World::new();
    world.person().run(&headless("worker")).ok();
    let record = world.record("s1");
    assert!(record.alive());

    assert_eq!(world.person().run(&["stop", "s1"]).ok(), "s1 stopped\n");
    assert!(!record.alive());
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "stopped");
    assert!(shown["start"]["stopped_at"].is_i64());
    assert_eq!(shown["start"]["ended_at"], Value::Null);
    let all: Value = world.person().json(&["agents", "--all"]);
    assert_eq!(all["agents"][0]["state"], "stopped");
    assert_eq!(
        world.person().json(&["agents"]),
        serde_json::json!({"agents": []})
    );
}

#[test]
fn stop_kills_a_process_group_that_ignores_sigterm_after_the_grace_period() {
    let world = World::new();
    world
        .person()
        .env("FAKE_KIND_CUE", "ignore-term")
        .run(&headless("stubborn"))
        .ok();
    let record = world.record("s1");
    let limits = Limits {
        grace: Duration::from_millis(300),
        ..Limits::default()
    };
    let asked = Instant::now();
    let stopped = world.person().run_with(limits, &["stop", "stubborn"]).ok();
    assert_eq!(stopped, "s1 stopped\n");
    // It outlived SIGTERM, until SIGKILL.
    assert!(asked.elapsed() >= limits.grace);
    assert!(!record.alive());
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "stopped");
}

#[test]
fn stop_of_an_ended_start_reports_it_ended_and_does_nothing_else() {
    let world = World::new();
    world
        .person()
        .env("FAKE_KIND_CUE", "say-exit:0")
        .run(&headless("done"))
        .ok();
    // Not yet observed: stop is the first to look.
    assert_eq!(world.person().run(&["stop", "s1"]).ok(), "s1 ended\n");
    let again: Value = world.person().json(&["stop", "s1"]);
    assert_eq!(again["start"]["state"], "ended");
    assert_eq!(again["start"]["stopped_at"], Value::Null);
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");
    assert_eq!(shown["start"]["stopped_at"], Value::Null);
}

#[test]
fn a_start_that_is_not_running_is_not_stopped_again() {
    let world = World::new();
    world.person().run(&headless("once")).ok();
    world.person().run(&["stop", "s1"]).ok();
    let message = world.person().run(&["stop", "s1"]).refused(1, "refused");
    assert_eq!(
        message,
        "s1 is not Running: it is stopped.\nhint: forge-crew show s1\n"
    );
    let message = world
        .person()
        .run(&["stop", "once"])
        .refused(1, "unknown-start");
    assert_eq!(
        message,
        "no Running Agent has the Label once.\nhint: forge-crew agents\n"
    );
}

#[test]
fn a_label_names_its_running_start_for_stop_and_its_latest_for_show_and_logs() {
    let world = World::new();
    world
        .person()
        .env("FAKE_KIND_CUE", "say-exit:0")
        .run(&headless("twice"))
        .ok();
    world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&headless("twice"))
        .refused(1, "failed");

    // The latest Start, s2, failed; s1 was seen Ended when s2 asked for its Label.
    let shown: Value = world.person().json(&["show", "twice"]);
    assert_eq!(shown["start"]["id"], "s2");
    let logs: Value = world.person().json(&["logs", "twice"]);
    assert_eq!(logs["start"], "s2");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");
    world
        .person()
        .run(&["stop", "twice"])
        .refused(1, "unknown-start");

    world.person().run(&headless("twice")).ok();
    let third = world.record("s3");
    assert_eq!(world.person().run(&["stop", "twice"]).ok(), "s3 stopped\n");
    assert!(!third.alive());
}
