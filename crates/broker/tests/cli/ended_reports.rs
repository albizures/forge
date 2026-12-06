//! Where other commands than `wait` tell of an Agent that Ended, and when they ask herdr.
use crate::support::{Caller, FakeHerdr, World, hasty, herdr::claude};
use std::sync::{Arc, Mutex};

const SESSION: &str = "session-of-reviewer";

/// A planner outside herdr, and a reviewer that herdr showed and shows no more.
fn gone(world: &World) -> (FakeHerdr, Caller, Caller) {
    let herdr = world.herdr();
    herdr.list([claude(SESSION, "w1:p1", "working")]);
    let reviewer = world.agent_in_herdr("reviewer");
    let planner = world.agent("planner");
    herdr.list([]);
    (herdr, planner, reviewer)
}

/// Replaces each time of day by `TIME`.
fn untimed(text: &str) -> String {
    text.split_inclusive([' ', ')', ']', ';', '.', '\n'])
        .map(|word| {
            let (time, end) = word.split_at(word.len() - 1);
            let digits = time.replace(':', "");
            if time.len() == 5 && digits.len() == 4 && digits.parse::<u16>().is_ok() {
                format!("TIME{end}")
            } else {
                word.to_owned()
            }
        })
        .collect()
}

#[test]
fn send_stores_first_and_then_looks_once() {
    let world = World::with_limits(hasty());
    let (herdr, planner, reviewer) = gone(&world);
    let before = herdr.requests();
    let seen = Arc::new(Mutex::new(String::new()));
    herdr.before_answering({
        let (seen, reviewer) = (Arc::clone(&seen), world.claude("session-of-reader"));
        reviewer.run(&["register", "--name", "reader"]).ok();
        let person = world.person();
        move |_| *seen.lock().unwrap() = person.run(&["read", "c1", "--operator"]).ok()
    });
    let sent = planner
        .run_input(&["send", "reviewer", "--request"], "Review it.")
        .ok();
    assert!(seen.lock().unwrap().contains("Review it."));
    assert_eq!(
        untimed(&sent),
        "sent c1.1 to reviewer as a Request, opening Conversation c1\n\
         reviewer is not waiting right now; it will see this when it next checks.\n\
         note: reviewer was not found in herdr at TIME; unknown whether it has Ended.\n\
         next: forge-broker wait c1.1 --timeout 12h (run in the background)\n"
    );
    let sent = planner
        .run_input(&["send", "c1", "--request"], "And that.")
        .ok();
    assert_eq!(
        untimed(&sent),
        "sent c1.2 to reviewer as a Request\n\
         reviewer has Ended (last seen TIME); this is stored for when that Session returns, or another continues reviewer.\n"
    );
    assert_eq!(herdr.requests(), before + 2);
    // It is found when the Session returns.
    herdr.recover();
    let read = reviewer.run(&["read", "c1"]).ok();
    assert!(
        read.contains("Review it.") && read.contains("And that."),
        "{read}"
    );
}

#[test]
fn a_refused_send_asks_nothing() {
    let world = World::new();
    let (herdr, planner, _) = gone(&world);
    let before = herdr.requests();
    planner
        .run_input(&["send", "reviewer"], "x".repeat(20_000))
        .failed(1);
    planner.run_input(&["send", "c7"], "Hello.").failed(1);
    planner.run_input(&["send", "planner"], "Hello.").failed(1);
    assert_eq!(herdr.requests(), before);
}

#[test]
fn read_and_reply_ask_nothing_and_reply_tells_what_is_known() {
    let world = World::with_limits(hasty());
    let (herdr, planner, reviewer) = gone(&world);
    for _ in 0..3 {
        reviewer.request("planner", "Plan it.");
    }
    let before = herdr.requests();
    planner.run(&["read", "c1"]).ok();
    planner.run(&["read", "c1.1"]).ok();
    planner.run(&["read", "c2"]).ok();
    planner.run(&["read", "c3"]).ok();
    let reply = |request: &str| {
        let replied = planner.run_input(&["reply", request], "Done.").ok();
        untimed(replied.lines().nth(1).unwrap())
    };
    assert_eq!(
        reply("c1.1"),
        "reviewer is not waiting right now; it will see this when it next checks."
    );
    assert_eq!(herdr.requests(), before);
    world.assert_state("reviewer", "unknown, not found in herdr");
    world.assert_state("reviewer", "Ended");
    let before = herdr.requests();
    assert_eq!(
        reply("c2.1"),
        "reviewer has Ended (last seen TIME); this is stored for when that Session returns, or another continues reviewer."
    );
    assert_eq!(herdr.requests(), before);
}

#[test]
fn inbox_lists_requests_whose_recipients_ended_apart() {
    let world = World::with_limits(hasty());
    let (herdr, planner, reviewer) = gone(&world);
    world.agent_in_herdr("writer");
    let fixer = world.claude("f").in_herdr(&world.herdr_socket());
    fixer.run(&["register", "--name", "fixer"]).ok();
    planner.request("reviewer", "Review it.");
    planner.request("writer", "Write it.");
    planner.request("fixer", "Fix it.");
    // What is owed, or was answered, has nobody looked up.
    reviewer.request("planner", "Plan it.");
    let before = herdr.requests();
    let listed = untimed(&planner.run(&["inbox"]).ok());
    assert_eq!(herdr.requests(), before + 1);
    assert!(
        listed.ends_with(
            "\nyou await a Reply, with: forge-broker wait <request> --timeout 12h (run in the background)\n\
             \u{20} c1.1  reviewer  TIME  \"Review it.\"  [not found in herdr at TIME]\n\
             \u{20} c2.1  writer    TIME  \"Write it.\"\n\
             \u{20} c3.1  fixer     TIME  \"Fix it.\"\n"
        ),
        "{listed}"
    );
    let listed = untimed(&planner.run(&["inbox"]).ok());
    assert!(
        listed.ends_with(
            "\n\
             \u{20} c2.1  writer  TIME  \"Write it.\"\n\
             \u{20} c3.1  fixer   TIME  \"Fix it.\"\n\
             \nwill not be answered unless the Session returns; the full text: forge-broker read <request>\n\
             \u{20} c1.1  reviewer  TIME  \"Review it.\"  [ended-without-reply, last seen TIME]\n"
        ),
        "{listed}"
    );
    // The state was only computed, and a late Reply settles the Call.
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run_input(&["reply", "c1.1"], "Late.").ok();
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        !listed.contains("c1.1") && !listed.contains("will not be"),
        "{listed}"
    );
    let before = herdr.requests();
    for (caller, request) in [(&world.claude("session-of-writer"), "c2"), (&fixer, "c3")] {
        caller.run(&["read", request]).ok();
        caller
            .run_input(&["reply", &format!("{request}.1")], "Done.")
            .ok();
    }
    planner.run(&["inbox"]).ok();
    assert_eq!(herdr.requests(), before);
}

#[test]
fn register_looks_once_and_says_whether_the_session_it_displaced_runs() {
    let world = World::with_limits(hasty());
    let herdr = world.herdr();
    let in_herdr = |session: &str| world.claude(session).in_herdr(&world.herdr_socket());
    let register = |session: &str, how: &str| {
        let before = herdr.requests();
        let registered = in_herdr(session).run(&["register", how, "planner"]).ok();
        assert_eq!(herdr.requests(), before + 1);
        untimed(registered.lines().nth(1).unwrap())
    };
    herdr.list([claude("s1", "w1:p1", "idle"), claude("s2", "w1:p2", "idle")]);
    in_herdr("s1").run(&["register", "--name", "planner"]).ok();
    assert_eq!(
        register("s2", "--continue"),
        "Session s1 is displaced (last seen TIME; herdr shows it, so it may still run)"
    );
    herdr.list([claude("s3", "w1:p2", "idle")]);
    assert_eq!(
        register("s3", "--replace"),
        "Session s2 is unregistered (last seen TIME; not found in herdr)"
    );
    // Seen never, it is not known to have stopped.
    assert_eq!(
        register("s4", "--continue"),
        "Session s3 is displaced (last seen TIME; herdr shows it, so it may still run)"
    );
    assert_eq!(
        register("s5", "--continue"),
        "Session s4 is displaced (last seen TIME; unknown whether it is still running)"
    );
    herdr.answer(|_| Some("{}".to_owned()));
    assert_eq!(
        register("s3", "--continue"),
        "Session s5 is displaced (last seen TIME; unknown whether it is still running)"
    );
}
