//! A `wait` on a Participant that cannot answer.
use crate::support::{Caller, Ran, World};
use forge_broker::Limits;
use std::thread;

/// Registers the Participants, and has the first send each other a Request, which it reads.
fn asked(world: &World, names: &[&str]) -> (Caller, Vec<Caller>) {
    let planner = world.participant("planner");
    let others = names.iter().map(|name| {
        let other = world.participant(name);
        let request = planner.request(name, "Review it.");
        other
            .run(&["read", request.split_once('.').unwrap().0])
            .ok();
        other
    });
    let others = others.collect();
    (planner, others)
}

/// Asserts a Recipient problem, and returns it with its time replaced by `TIME`.
#[track_caller]
fn problem(ran: &Ran) -> String {
    assert_eq!((ran.code, ran.stderr.as_str()), (4, ""), "{ran:?}");
    untimed(&ran.stdout)
}

fn untimed(text: &str) -> String {
    match text.split_once("Retired at ") {
        Some((before, after)) => {
            format!(
                "{before}Retired at TIME{}",
                &after[after.find(". ").unwrap()..]
            )
        }
        None => text.to_owned(),
    }
}

const RETIRED: &str = "recipient retired: reviewer was Retired at TIME. c1.1 has no Reply.\n\
     next: tell your user. Waiting on c1.1 again returns at once; leave it out.\n";
const MOVED: &str = "recipient has no session: reviewer's Session now acts as fixer. c1.1 has no Reply.\n\
     next: tell your user. Waiting on c1.1 again returns at once; leave it out.\n";

#[test]
fn a_retired_recipient_is_reported_at_once() {
    let world = World::without_signs();
    let (planner, _) = asked(&world, &["reviewer"]);
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    world
        .claude("new")
        .run(&["register", "--replace", "reviewer"])
        .ok();
    assert_eq!(problem(&wait.end()), RETIRED);
    assert_eq!(problem(&planner.run(&["wait", "c1.1"])), RETIRED);
}

#[test]
fn a_recipient_whose_session_moved_is_reported_at_once() {
    let world = World::without_signs();
    let (planner, others) = asked(&world, &["reviewer"]);
    world.participant("fixer");
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    others[0].run(&["register", "--continue", "fixer"]).ok();
    assert_eq!(problem(&wait.end()), MOVED);
    assert_eq!(problem(&planner.run(&["wait", "c1.1"])), MOVED);
    // Its Session may come to act as none.
    world
        .claude("third")
        .run(&["register", "--continue", "fixer"])
        .ok();
    assert!(
        problem(&planner.run(&["wait", "c1.1"]))
            .starts_with("recipient has no session: no Session acts as reviewer. c1.1 "),
    );
    // Once one continues it, there is something to wait for again.
    world
        .claude("fourth")
        .run(&["register", "--continue", "reviewer"])
        .ok();
    assert_eq!(planner.run(&["wait", "c1.1", "--timeout", "1s"]).code, 3);
}

#[test]
fn a_continued_recipient_is_waited_for_on_its_new_session() {
    let world = World::without_signs();
    let (planner, others) = asked(&world, &["reviewer"]);
    world.participant("fixer");
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    let new = world.pi("new");
    new.run(&["register", "--continue", "reviewer"]).ok();
    // What the displaced Session goes on to do says nothing of it.
    others[0].run(&["register", "--continue", "fixer"]).ok();
    world.until_waiting("planner", true);
    new.run_input(&["reply", "c1.1"], "Done.").ok();
    assert_eq!(
        wait.end().ok(),
        "reply: c1.2 from reviewer answers c1.1 (ok)\nnext: forge-broker read c1\n"
    );
}

#[test]
fn problems_are_reported_for_request_targets_only() {
    let world = World::without_signs();
    let (planner, _) = asked(&world, &["reviewer", "writer"]);
    for name in ["reviewer", "writer"] {
        world
            .claude(&format!("new-{name}"))
            .run(&["register", "--replace", name])
            .ok();
    }
    let ran = planner.run(&["wait", "c1", "c2", "--timeout", "1s"]);
    assert_eq!(ran.code, 3, "{ran:?}");
    assert!(!ran.stdout.contains("replaced"), "{ran:?}");
    // With no target, they are listed on timeout.
    let ran = planner.run(&["wait", "--timeout", "1s"]);
    assert_eq!(ran.code, 3, "{ran:?}");
    let lines: Vec<String> = ran.stdout.lines().map(untimed).collect();
    assert_eq!(
        &lines[1..3],
        [
            "recipient retired: reviewer was Retired at TIME. c1.1 has no Reply.",
            "recipient retired: writer was Retired at TIME. c2.1 has no Reply."
        ]
    );
    // One among several targets is enough, and they come in the order given.
    let ran = planner.run(&["wait", "c2.1", "c1", "c1.1"]);
    assert_eq!(ran.code, 4, "{ran:?}");
    let lines: Vec<String> = ran.stdout.lines().map(untimed).collect();
    assert_eq!(
        lines,
        [
            "recipient retired: writer was Retired at TIME. c2.1 has no Reply.",
            "recipient retired: reviewer was Retired at TIME. c1.1 has no Reply.",
            "next: tell your user. Waiting on c2.1 or c1.1 again returns at once; leave them out.",
        ]
    );
}

#[test]
fn mail_wins_over_every_problem() {
    let world = World::without_signs();
    let (planner, others) = asked(&world, &["reviewer", "writer", "tester"]);
    others[0].run_input(&["reply", "c1.1"], "Done.").ok();
    others[1].send("c2", "A question.");
    for name in ["reviewer", "writer", "tester"] {
        world
            .claude(&format!("new-{name}"))
            .run(&["register", "--replace", name])
            .ok();
    }
    let reply = "reply: c1.2 from reviewer answers c1.1 (ok)\nnext: forge-broker read c1\n";
    assert_eq!(planner.run(&["wait", "c1.1"]).ok(), reply);
    assert_eq!(planner.run(&["wait", "c3.1", "c1.1"]).ok(), reply);
    assert_eq!(
        planner.run(&["wait", "c2.1"]).ok(),
        "mail: c2.2 from writer\nnext: forge-broker read c2\n"
    );
    // Read, a Reply still wins, and a mere Message no longer does.
    planner.run(&["read", "c1"]).ok();
    planner.run(&["read", "c2"]).ok();
    assert_eq!(
        planner.run(&["wait", "c3.1", "c1.1"]).ok(),
        "settled: c1.1 was answered by c1.2 (ok), already read\n"
    );
    assert!(problem(&planner.run(&["wait", "c2.1"])).starts_with("recipient retired: writer "));
}

#[test]
fn what_is_stored_before_a_problem_wins_however_late_it_is_seen() {
    let world = World::without_signs();
    let planner = world.participant("planner");
    world.participant("fixer");
    for round in 1..=30 {
        let reviewer = world.claude(&format!("s{round}"));
        let name = format!("reviewer-{round}");
        reviewer.run(&["register", "--name", &name]).ok();
        let request = planner.request(&name, "Review it.");
        reviewer.run(&["read", &format!("c{round}")]).ok();
        // Many, so that the commands below come between the steps of some.
        let waits = [(); 40].map(|()| {
            let (planner, request) = (planner.clone(), request.clone());
            thread::spawn(move || planner.run_with(Limits::default(), &["wait", &request]))
        });
        world.until_waiting("planner", true);
        // Its Session replies, or asks, and leaves at the same time, while others make the waits look.
        let others = [(); 8].map(|()| {
            let other = world.claude("session-of-planner");
            thread::spawn(move || other.run(&["inbox"]).ok())
        });
        let moving = {
            let reviewer = reviewer.clone();
            thread::spawn(move || reviewer.run(&["register", "--continue", "fixer"]).ok())
        };
        let conversation = format!("c{round}");
        let said = if round % 3 == 0 {
            reviewer.run_input(&["reply", &request], "Done.")
        } else {
            reviewer.run_input(&["send", &conversation], "Which branch?")
        };
        moving.join().unwrap();
        for other in others {
            other.join().unwrap();
        }
        for wait in waits {
            let ran = wait.join().unwrap();
            if said.code == 0 {
                assert!(
                    ran.ok()
                        .ends_with(&format!("\nnext: forge-broker read {conversation}\n"))
                );
            } else {
                assert!(problem(&ran).starts_with("recipient has no session: "));
            }
        }
        planner.run(&["read", &conversation]).ok();
    }
}
