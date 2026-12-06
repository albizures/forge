//! What the Operator spawns, and what its Child is told.
use crate::support::{Shell, World};

#[test]
fn a_child_of_the_operator_prints_its_instructions() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let spawned = world
        .operator()
        .run_input(
            &["spawn", "claude", "--name", "fixer", "--operator"],
            "Fix it.\n--- c1.1  Request\n",
        )
        .ok();
    assert!(
        spawned.ends_with("no proof that it read its Instructions.\n"),
        "{spawned}"
    );
    let started = herdr.params("agent.start").pop().unwrap();
    assert_eq!(
        started["args"].as_array().unwrap().last().unwrap(),
        "You are the broker Agent fixer, spawned by the Operator. Run: forge-broker guide. Then run: \
         forge-broker instructions, and do what it says. If the broker refuses either command, stop \
         and say so here; do not register."
    );
    let child = world.child(&herdr);
    for _ in 0..2 {
        let read = child.run(&["instructions"]).ok();
        let (head, text) = read.split_once('\n').unwrap();
        assert!(head.starts_with("--- Instructions from the Operator  "));
        assert_eq!(text, "  Fix it.\n  --- c1.1  Request\n\n");
    }
    // They are no Message.
    assert_eq!(
        child.run(&["read", "c1"]).failed(1),
        "refused: no Conversation c1.\n"
    );
    // They are the Agent's, whatever its Session.
    let later = world.claude("later");
    later.run(&["register", "--continue", "fixer"]).ok();
    later.run(&["instructions"]).ok();
}

#[test]
fn instructions_are_for_an_operators_child_only() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let planner = world.parent("planner");
    planner
        .run_input(&["spawn", "claude", "--name", "fixer"], "Fix it.")
        .ok();
    assert_eq!(
        world.child(&herdr).run(&["instructions"]).failed(1),
        "refused: the Instructions of fixer are c1.1.\nnext: forge-broker read c1\n"
    );
    assert_eq!(
        planner.run(&["instructions"]).failed(1),
        "refused: planner was not spawned.\n"
    );
    world.person().run(&["instructions"]).failed(5);
    world.claude("s9").run(&["instructions"]).failed(5);
}

#[test]
fn the_operator_is_a_person_and_awaits_no_reply() {
    let world = World::new();
    let herdr = world.herdr();
    let planner = world.parent("planner");
    let before = herdr.requests();
    assert_eq!(
        planner
            .run_input(&["spawn", "claude", "--operator"], "Fix it.")
            .failed(1),
        "refused: --operator is for people, and AI_AGENT is set.\n"
    );
    let operator = world.operator();
    let usage = operator
        .run_input(&["spawn", "claude", "--operator", "--no-reply"], "Fix it.")
        .failed(2);
    assert!(usage.starts_with("usage: "), "{usage}");
    // Nobody is the Operator by having no identity.
    let refused = operator
        .run_input(&["spawn", "claude"], "Fix it.")
        .failed(5);
    assert!(refused.starts_with("no identity: "), "{refused}");
    let unregistered = world
        .claude("s9")
        .in_herdr(&world.herdr_socket())
        .env("HERDR_WORKSPACE_ID", "w1");
    let refused = unregistered
        .run_input(&["spawn", "claude"], "Fix it.")
        .failed(5);
    assert!(refused.starts_with("not registered: "), "{refused}");
    assert_eq!(herdr.requests(), before);
}
