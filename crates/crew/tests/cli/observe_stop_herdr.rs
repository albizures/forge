//! Observing Agents in herdr tabs when asked, and stopping them by closing their tab.
use crate::support::{Ran, Shell, TAB, World, system_program};
use serde_json::{Value, json};
use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

#[test]
fn an_agent_herdr_no_longer_shows_is_ended_on_the_next_look() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .ok();
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");

    herdr.drop_agents();
    let shown: Value = world.person().json(&["show", "fixer"]);
    assert_eq!(shown["start"]["state"], "ended");
    assert!(shown["start"]["ended_at"].is_i64());
    assert_eq!(world.person().json(&["agents"]), json!({"agents": []}));
}

#[test]
fn a_herdr_that_does_not_answer_never_makes_an_agent_ended() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .ok();
    herdr.drop_agents();
    let state = |world: &World| world.person().json(&["show", "s1"])["start"]["state"].clone();

    herdr.hang_up_on("agent.list");
    assert_eq!(state(&world), "started");
    herdr.refuse("agent.list", "internal_error");
    assert_eq!(state(&world), "started");
    herdr.answer_with(
        "agent.list",
        "{\"id\":\"crew\",\"result\":{\"type\":\"something_else\"}}",
    );
    assert_eq!(state(&world), "started");
    let agents: Value = world.person().json(&["agents"]);
    assert_eq!(agents["agents"][0]["state"], "started");

    // No herdr on the socket at all.
    drop(herdr);
    std::fs::remove_file(world.herdr_socket()).unwrap();
    assert_eq!(state(&world), "started");
}

#[test]
fn an_uncertain_start_whose_agent_herdr_shows_becomes_started() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    herdr.run_nothing();
    world
        .in_herdr()
        .run_with(quick(), &["start", "claude", "--label", "fixer"])
        .refused(7, "uncertain");
    herdr.show_agent("claude");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");
    assert_eq!(shown["start"]["ended_at"], Value::Null);
}

#[test]
fn an_uncertain_start_with_no_agent_of_its_kind_is_ended() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    herdr.run_nothing();
    world
        .in_herdr()
        .run_with(quick(), &["start", "claude", "--label", "fixer"])
        .refused(7, "uncertain");
    // An agent of another Kind in its pane is not its Agent.
    herdr.show_agent("pi");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");
}

/// Limits under which a herdr launch gives up soon.
fn quick() -> forge_crew::Limits {
    forge_crew::Limits {
        launch: std::time::Duration::from_millis(600),
        lookup: std::time::Duration::from_millis(200),
        poll: std::time::Duration::from_millis(20),
        ..forge_crew::Limits::default()
    }
}

#[test]
fn stop_closes_the_tab_and_records_it_stopped() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .ok();
    let record = world.record("s1");
    assert!(record.alive());

    // From anywhere: the recorded herdr is asked, not the Caller's.
    assert_eq!(world.person().run(&["stop", "fixer"]).ok(), "s1 stopped\n");
    assert_eq!(herdr.params("tab.close"), [json!({"tab_id": TAB})]);
    assert!(!record.alive());
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "stopped");
    assert!(shown["start"]["stopped_at"].is_i64());
    assert_eq!(shown["start"]["ended_at"], Value::Null);
}

#[test]
fn stop_returns_only_once_everything_in_the_tab_has_ended() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .ok();
    // Joins the tab's process group once that has been killed, so it stands for a process there
    // that is slow to end.
    let (joined, has_joined) = mpsc::channel();
    herdr.when_killed(move |group| {
        let slow = Command::new(system_program("sleep"))
            .arg("60")
            .process_group(group.as_raw_pid())
            .spawn()
            .unwrap();
        joined.send(slow).unwrap();
    });

    let mut stop = world
        .person()
        .command(&["stop", "fixer"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut slow = has_joined.recv_timeout(Duration::from_secs(30)).unwrap();
    // A stop that does not wait for it would soon return.
    std::thread::sleep(Duration::from_millis(300));
    let early = stop.try_wait().unwrap();
    slow.kill().unwrap();
    slow.wait().unwrap();
    assert_eq!(early, None, "stopped before the tab's processes had ended");
    let ran = Ran::from(stop.wait_with_output().unwrap());
    assert_eq!(ran.ok(), "s1 stopped\n");
}

#[test]
fn stop_does_not_wait_for_a_zombie_in_the_tab() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let _herdr = world.herdr(&shell);
    world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .ok();
    let (group, _) = world.record("s1").group_and_session();
    // Killed with the tab, and left a zombie until the stop has returned, as an orphan is for good
    // where nothing reaps orphans.
    let mut zombie = Command::new(system_program("sleep"))
        .arg("60")
        .process_group(group)
        .spawn()
        .unwrap();
    let ran = world.person().run(&["stop", "fixer"]);
    zombie.wait().unwrap();
    assert_eq!(ran.ok(), "s1 stopped\n");
}

#[test]
fn a_close_herdr_refuses_or_does_not_answer_leaves_the_state_unchanged() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    world
        .in_herdr()
        .run(&["start", "claude", "--label", "fixer"])
        .ok();

    herdr.refuse("tab.close", "tab_not_found");
    let message = world
        .person()
        .run(&["stop", "s1"])
        .refused(1, "stop-failed");
    assert_eq!(
        message,
        "s1 may still be running, and its State is unchanged: herdr did not close its tab: \
         refused (\"tab_not_found\").\nhint: forge-crew show s1\n"
    );
    herdr.hang_up_on("tab.close");
    world
        .person()
        .run(&["stop", "s1"])
        .refused(1, "stop-failed");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");
    assert_eq!(shown["start"]["stopped_at"], Value::Null);
    assert!(world.record("s1").alive());
}
