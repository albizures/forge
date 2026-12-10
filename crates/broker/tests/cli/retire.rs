//! The Operator Retiring the Agent that holds a Name, which frees it.
use crate::support::{Caller, TestIssuer, World, principal};

#[test]
fn the_operator_retires_the_holder_and_the_name_is_free() {
    let world = World::new();
    let operator = world.person();
    world.agent("reviewer");
    assert_eq!(
        operator.run(&["retire", "reviewer", "--operator"]).ok(),
        "Retired reviewer; the Name is free\n"
    );
    let listed = operator.run(&["agents"]).ok();
    assert!(!listed.contains("reviewer"), "{listed}");
    // A second run finds nobody to Retire, and says so.
    let again = operator
        .run(&["retire", "reviewer", "--operator"])
        .failed(1);
    assert!(
        again.starts_with("refused: reviewer was Retired at "),
        "{again}"
    );
    assert!(again.ends_with(", and the Name is free.\n"), "{again}");
    // Anyone may take the Name, as a new Agent.
    assert_eq!(
        world
            .claude("s9")
            .run(&["register", "--name", "reviewer"])
            .ok(),
        "registered as reviewer\nnext: forge-broker inbox\n"
    );
}

#[test]
fn a_name_nobody_ever_held_is_refused_as_free() {
    let world = World::new();
    assert_eq!(
        world
            .person()
            .run(&["retire", "reviewer", "--operator"])
            .failed(1),
        "refused: nobody is called reviewer, and the Name is free.\n"
    );
    assert_eq!(
        world
            .person()
            .run(&["retire", "Not A Name", "--operator"])
            .failed(1)
            .lines()
            .next()
            .map(|line| line.starts_with("refused: ")),
        Some(true)
    );
}

#[test]
fn retire_is_the_operators_and_refused_to_agents_and_token_holders() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    world.agent("reviewer");
    let token = issuer.token(&principal());
    assert_eq!(
        world.person().run(&["retire", "reviewer"]).failed(1),
        "refused: retire is the Operator's, and needs --operator.\n"
    );
    let command = ["retire", "reviewer", "--operator"];
    for agent in [
        world.claude("s1"),
        world.person().env("AI_AGENT", "anything"),
    ] {
        assert_eq!(
            agent.run(&command).failed(1),
            "refused: --operator is for people, and AI_AGENT is set.\n"
        );
    }
    // A token holder, on the Restricted Socket and on broker.sock.
    for holder in [
        world.token_holder(&token),
        world.person().env("FORGE_IDENTITY", token.as_str()),
    ] {
        let refused = holder.run(&command).failed(1);
        assert!(refused.contains("not for a token holder"), "{refused}");
    }
    // The Restricted Socket without a token: no Operator is served there.
    let reached = world
        .token_holder(&token)
        .without_env("FORGE_IDENTITY")
        .run(&command)
        .failed(5);
    assert!(reached.starts_with("no identity: "), "{reached}");
    // reviewer still holds its Name.
    let listed = world.person().run(&["agents"]).ok();
    assert!(listed.contains("reviewer"), "{listed}");
}

/// Every command a token holder might run, each with a vendor Session too, so that nothing stops
/// it before the daemon reads its token.
const COMMANDS: [&[&str]; 7] = [
    &["register"],
    &["register", "--name", "child"],
    &["agents"],
    &["send", "planner"],
    &["inbox"],
    &["read", "c1"],
    &["reply", "c1.1"],
];

#[test]
fn a_retired_principal_is_refused_on_every_command_on_both_sockets() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    let token = issuer.token(&someone);
    world
        .token_holder(&token)
        .run(&["register", "--name", "child"])
        .ok();
    world.agent("planner").request("child", "Review it.");
    world.person().run(&["retire", "child", "--operator"]).ok();
    let with_session = |caller: Caller| {
        caller
            .env("AI_AGENT", "claude-code_2-1-333_agent")
            .env("CLAUDE_CODE_SESSION_ID", "s-child")
    };
    for holder in [
        with_session(world.token_holder(&token)),
        with_session(world.person().env("FORGE_IDENTITY", token.as_str())),
    ] {
        for command in COMMANDS {
            let refused = holder.run_input(command, "Hello.").failed(5);
            assert!(
                refused.starts_with("agent retired: child was Retired at "),
                "{command:?}: {refused}"
            );
            assert!(
                refused.ends_with(".\nnext: stop using the broker and tell your user.\n"),
                "{command:?}: {refused}"
            );
        }
    }
    // A new token for the same Principal is refused too: the binding is for good.
    let refused = world
        .token_holder(&issuer.token(&someone))
        .run(&["register"])
        .failed(5);
    assert!(refused.starts_with("agent retired: "), "{refused}");
}

#[test]
fn a_retired_host_session_is_told_as_after_a_replace() {
    let world = World::without_signs();
    let reviewer = world.agent("reviewer");
    let wait = reviewer.start(&["wait"]);
    world.until_waiting("reviewer", true);
    world
        .person()
        .run(&["retire", "reviewer", "--operator"])
        .ok();
    // Its wait is told, as a waiter whose Agent is replaced is.
    let failed = wait.end().failed(5);
    assert!(
        failed.starts_with("agent retired: reviewer was Retired at "),
        "{failed}"
    );
    assert!(
        failed.ends_with(".\nnext: stop using the broker and tell your user.\n"),
        "{failed}"
    );
    // After that, the Session is merely unregistered.
    let failed = reviewer.run(&["inbox"]).failed(5);
    assert!(failed.starts_with("not registered: "), "{failed}");
}

#[test]
fn unsettled_calls_to_a_retired_agent_go_as_after_a_replace() {
    let world = World::without_signs();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.request("c1", "Which branch?");
    reviewer.run(&["read", "c1"]).ok();
    planner.run(&["read", "c1"]).ok();
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    world
        .person()
        .run(&["retire", "reviewer", "--operator"])
        .ok();
    // The waiting sender is told at once, and again if it waits on the Request again.
    for ran in [wait.end(), planner.run(&["wait", "c1.1"])] {
        assert_eq!((ran.code, ran.stderr.as_str()), (4, ""), "{ran:?}");
        assert!(
            ran.stdout
                .starts_with("recipient retired: reviewer was Retired at "),
            "{ran:?}"
        );
        assert!(
            ran.stdout.ends_with(
                ". c1.1 has no Reply.\nnext: tell your user. Waiting on c1.1 again returns at once; leave it out.\n"
            ),
            "{ran:?}"
        );
    }
    // Nothing more goes to it, nor is its Request answered.
    for args in [&["send", "c1"][..], &["reply", "c1.2"]] {
        let refused = planner.run_input(args, "Hello.").failed(1);
        assert!(
            refused.starts_with("recipient retired: reviewer was Retired at "),
            "{args:?}: {refused}"
        );
    }
}
