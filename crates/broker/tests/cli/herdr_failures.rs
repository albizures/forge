//! A herdr that does not answer as expected.
use crate::support::{
    FakeHerdr, World, hasty,
    herdr::{claude, pi, unidentified},
    short,
};
use forge_broker::Limits;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Answers with this result.
fn result(result: &Value) -> String {
    json!({"id": "broker", "result": result}).to_string()
}

/// Asserts that no command fails, and that nothing is known of an Agent that was seen before.
#[track_caller]
fn assert_unknown(world: &World, what: &str) {
    world.assert_state("reviewer", "unknown");
    let planner = world.claude("session-of-planner");
    planner.run(&["inbox"]).ok();
    let sent = planner.run_input(&["send", "c1"], "Hello.").ok();
    assert_eq!(
        sent.lines().nth(1),
        Some("reviewer is not waiting right now; it will see this when it next checks."),
        "{what}"
    );
    let new = world.claude("new").in_herdr(&world.herdr_socket());
    new.run(&["register", "--name", "new"]).ok();
    new.run(&["register", "--continue", "other"]).ok();
    world
        .claude("session-of-other")
        .run(&["register", "--continue", "other"])
        .ok();
    new.run(&["register", "--replace", "new"]).ok();
}

fn seen_before(world: &World, herdr: &FakeHerdr) {
    herdr.list([
        claude("session-of-reviewer", "w1:p1", "idle"),
        claude("session-of-other", "w1:p2", "idle"),
    ]);
    world.agent_in_herdr("other");
    world.agent_in_herdr("reviewer");
    world
        .agent_in_herdr("planner")
        .request("reviewer", "Review it.");
    world.assert_state("reviewer", "in herdr");
    herdr.list([]);
}

#[test]
fn an_answer_that_cannot_be_read_is_unknown() {
    let world = World::with_limits(hasty());
    let herdr = world.herdr();
    seen_before(&world, &herdr);
    let session = |session: Value| {
        let mut agent = claude("other", "w1:p1", "idle");
        agent["agent_session"] = session;
        result(&json!({"type": "agent_list", "agents": [agent]}))
    };
    let mut no_pane = claude("other", "w1:p1", "idle");
    no_pane.as_object_mut().unwrap().remove("pane_id");
    let mut no_state = claude("other", "w1:p1", "idle");
    no_state["agent_status"] = json!(7);
    let error = json!({"code": "unknown_method", "message": "no such method"});
    let answers = [
        String::new(),
        "not JSON".to_owned(),
        "{}".to_owned(),
        "[]".to_owned(),
        json!({"id": "broker", "error": error}).to_string(),
        json!({"id": "broker", "error": error, "result": {"type": "agent_list", "agents": []}})
            .to_string(),
        json!({"id": "broker", "error": "no"}).to_string(),
        result(&json!({"type": "agent_list"})),
        result(&json!({"type": "agents", "agents": []})),
        result(&json!({"agents": []})),
        result(&json!({"type": "agent_list", "agents": {}})),
        result(&json!({"type": "agent_list", "agents": [null]})),
        result(&json!({"type": "agent_list", "agents": [no_pane]})),
        result(&json!({"type": "agent_list", "agents": [no_state]})),
        // A Session of ours in a form that is not known may be the one sought.
        session(json!("session-of-reviewer")),
        session(json!({"agent": "claude", "kind": "path", "value": "/x/session-of-reviewer"})),
        session(json!({"agent": "pi", "kind": "id", "value": "s"})),
        session(json!({"agent": "claude", "kind": "id"})),
    ];
    for answer in answers {
        let what = format!("{answer:?}");
        herdr.answer(move |_| Some(answer.clone()));
        assert_unknown(&world, &what);
    }
    // Those of other vendors are in any form.
    herdr.recover();
    let mut other = claude("other", "w1:p1", "idle");
    other["agent_session"] = json!({"agent": "codex", "kind": "new", "value": "s"});
    herdr.list([
        other,
        unidentified("w1:p2", "idle"),
        pi("s", "w1:p3", "idle"),
    ]);
    world.assert_state("reviewer", "unknown, not found in herdr");
}

#[test]
fn an_absent_herdr_is_unknown() {
    let world = World::with_limits(hasty());
    let herdr = world.herdr();
    seen_before(&world, &herdr);
    drop(herdr);
    let planner = world.claude("session-of-planner");
    let waited = planner.run(&["wait", "c1.1", "--timeout", "1s"]);
    assert_eq!(waited.code, 3, "{waited:?}");
    assert_unknown(&world, "nobody listens");
    std::fs::remove_file(world.herdr_socket()).unwrap();
    assert_unknown(&world, "no socket");
    std::fs::write(world.herdr_socket(), "").unwrap();
    assert_unknown(&world, "no socket but a file");
}

#[test]
fn a_slow_herdr_is_unknown_and_holds_a_command_up_only_for_the_limit() {
    let limits = Limits {
        lookup: Duration::from_millis(300),
        absence: Duration::ZERO,
        ..Limits::default()
    };
    let world = World::with_limits(limits);
    let herdr = world.herdr();
    seen_before(&world, &herdr);
    herdr.answer(|_| None);
    assert_unknown(&world, "silent");
    // The herdrs are asked all at once.
    let others: Vec<FakeHerdr> = (0..20)
        .map(|number| {
            let socket = world.root().join(format!("{number}.sock"));
            let other = FakeHerdr::new(&socket);
            let agent = world.claude(&format!("s{number}")).in_herdr(&socket);
            agent
                .run(&["register", "--name", &format!("a{number}")])
                .ok();
            other.answer(|_| None);
            other
        })
        .collect();
    let started = Instant::now();
    world.person().run(&["agents"]).ok();
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(others.iter().all(|other| other.requests() == 2));
}

#[test]
fn a_stopping_daemon_is_not_held_up_by_a_slow_herdr() {
    let mut world = World::with_limits(Limits {
        lookup: Duration::from_secs(600),
        drain: Duration::from_millis(100),
        ..Limits::default()
    });
    let herdr = world.herdr();
    world.agent_in_herdr("one");
    herdr.answer(|_| None);
    let listing = world.person();
    let listing = std::thread::spawn(move || listing.run_with(short(), &["agents"]));
    while herdr.requests() < 2 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let started = Instant::now();
    world.stop();
    assert!(started.elapsed() < Duration::from_secs(4));
    assert_eq!(listing.join().unwrap().code, 6);
}

#[test]
fn a_herdr_of_another_protocol_is_used_as_far_as_it_can_be_read() {
    let world = World::new();
    let herdr = world.herdr();
    herdr.speak(23);
    seen_before(&world, &herdr);
    // No protocol number is needed, so none is asked for.
    assert!(herdr.methods().iter().all(|method| method == "agent.list"));
    herdr.answer(|_| Some(result(&json!({"type": "agent_list", "list": []}))));
    assert_unknown(&world, "another form");
}
