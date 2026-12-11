//! Where other commands suggest a `wait`: in the background on Claude, in the foreground on Pi,
//! for 30 minutes; a timed-out `wait` suggests waiting again as long as before.
use crate::support::{Caller, World};

fn vendors(world: &World) -> [(Caller, &'static str); 2] {
    [
        (world.claude("a"), "(run in the background)"),
        (world.pi("b"), "(in the foreground)"),
    ]
}

#[test]
fn send_suggests_to_wait_for_the_reply() {
    let world = World::new();
    world.participant("reviewer");
    let reviewer = world.claude("session-of-reviewer");
    for (conversation, (caller, how)) in ["c1", "c2"].into_iter().zip(vendors(&world)) {
        caller.run(&["register"]).ok();
        let sent = caller
            .run_input(&["send", "reviewer", "--request"], "Review it.")
            .ok();
        assert!(
            sent.ends_with(&format!(
                "\nnext: forge-broker wait {conversation}.1 --timeout 30m {how}\n"
            )),
            "{sent}"
        );
        let sent = caller.run_input(&["send", conversation], "And that.").ok();
        assert!(!sent.contains("forge-broker wait"), "{sent}");
        reviewer.send(conversation, "Later.");
        let sent = caller
            .run_input(&["send", conversation, "--request"], "Another.")
            .ok();
        assert!(
            sent.ends_with(&format!(
                "\nnext: forge-broker read {conversation} (1 unread), then forge-broker wait {conversation}.4 --timeout 30m {how}\n"
            )),
            "{sent}"
        );
    }
}

#[test]
fn send_suggests_no_wait_that_would_end_at_once() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    world.participant("fixer");
    reviewer.run(&["register", "--continue", "fixer"]).ok();
    let sent = planner
        .run_input(&["send", "reviewer", "--request"], "Review it.")
        .ok();
    assert!(!sent.contains("forge-broker wait"), "{sent}");
}

#[test]
fn inbox_suggests_to_wait_for_replies() {
    let world = World::new();
    world.participant("reviewer");
    for (caller, how) in vendors(&world) {
        caller.run(&["register"]).ok();
        caller.request("reviewer", "Review it.");
        let listed = caller.run(&["inbox"]).ok();
        assert!(
            listed.contains(&format!(
                "\nyou await a Reply, with: forge-broker wait <request> --timeout 30m {how}\n  c"
            )),
            "{listed}"
        );
    }
}

#[test]
fn read_suggests_to_wait_for_the_answer_to_a_question() {
    let world = World::new();
    let planner = world.participant("planner");
    for (number, (caller, how)) in (1..).zip(vendors(&world)) {
        caller
            .run(&["register", "--name", &format!("r{number}")])
            .ok();
        planner.request(&format!("r{number}"), "Review it.");
        let read = caller.run(&["read", &format!("c{number}")]).ok();
        assert!(
            read.ends_with(&format!(
                "next: do it, then forge-broker reply c{number}.1; to ask first, forge-broker send c{number}, \
                 then forge-broker wait c{number} --timeout 30m {how}\n"
            )),
            "{read}"
        );
    }
}
