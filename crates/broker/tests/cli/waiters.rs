//! Who is waiting, as others see it.
use crate::support::{Proxy, World};

#[test]
fn participants_shows_whether_a_participant_waits() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    world.until_waiting("planner", false);
    let head = world.person().run(&["participants"]).ok();
    assert!(
        head.starts_with("NAME      VENDOR  SEEN   SESSION  WAITING  NOTICES  DIRECTORY\n"),
        "{head}"
    );
    let first = planner.start(&["wait"]);
    let second = planner.start(&["wait"]);
    world.until_waiting("planner", true);
    world.until_waiting("reviewer", false);
    // One that is killed is forgotten, and the other still counts.
    first.kill();
    world.until_waiting("planner", true);
    second.kill();
    world.until_waiting("planner", false);
    planner.run(&["wait", "--timeout", "1s"]);
    world.until_waiting("planner", false);
}

#[test]
fn senders_are_told_whether_the_recipient_waits_for_it() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    let waiting = "reviewer is waiting for this.\n";
    let not = "reviewer is not waiting and takes no Notices; it will see this only when it next checks.\n";
    let send = |target: &str| {
        let sent = planner.run_input(&["send", target], "Hello.").ok();
        sent.split_once('\n').unwrap().1.to_owned()
    };
    assert_eq!(send("reviewer"), not);
    reviewer.run(&["read", "c1"]).ok();
    reviewer.request("c1", "Which branch?");
    planner.run(&["read", "c1"]).ok();
    send("reviewer");
    reviewer.run(&["read", "c2"]).ok();
    for (targets, to, told) in [
        (&[][..], "c1", waiting),
        (&["c1"], "c1", waiting),
        (&["c1.2"], "c1", waiting),
        (&["c2", "c1"], "c1", waiting),
        (&["c2"], "c1", not),
        (&["c1.2"], "c2", not),
    ] {
        let wait = reviewer.start(&[&["wait"], targets].concat());
        world.until_waiting("reviewer", true);
        assert_eq!(send(to), told, "{targets:?} {to}");
        if told == waiting {
            assert!(wait.end().ok().starts_with("mail: "));
        } else {
            wait.kill();
        }
        world.until_waiting("reviewer", false);
        for read in ["c1", "c2"] {
            reviewer.run(&["read", read]).ok();
        }
    }
    let wait = reviewer.start(&["wait", "c1.2"]);
    world.until_waiting("reviewer", true);
    assert_eq!(
        planner.run_input(&["reply", "c1.2"], "feat/x.").ok(),
        format!("replied c1.8 to c1.2 (ok); this is final\n{waiting}next: forge-broker inbox\n")
    );
    assert!(wait.end().ok().starts_with("reply: c1.8 "));
}

#[test]
fn a_repeated_send_does_not_know_whether_the_recipient_waited() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("reviewer");
    let socket = world.side_socket("proxy");
    let _proxy = Proxy::start(&socket, &world.socket(), 1);
    assert_eq!(
        planner
            .through(&socket)
            .run_input(&["send", "reviewer"], "Hello.")
            .ok(),
        "sent c1.1 to reviewer, opening Conversation c1\n\
         unknown whether reviewer was waiting for this.\n"
    );
}
