//! Blocked Principals: the Operator refuses a Principal's tokens without Retiring its Participant.
use crate::support::{Caller, TestIssuer, World, principal};

/// The rows of `block list`, as their Principals, after checking each shows a time.
#[track_caller]
fn listed(operator: &Caller) -> Vec<String> {
    let listed = operator.run(&["block", "list", "--operator"]).ok();
    if listed == "no Principals are Blocked\n" {
        return Vec::new();
    }
    let mut lines = listed.lines();
    let head: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(head, ["PRINCIPAL", "BLOCKED"], "{listed}");
    lines
        .map(|line| {
            let cells: Vec<&str> = line.split_whitespace().collect();
            assert!(cells.len() >= 2, "{listed}");
            assert!(cells[1].contains(':'), "no time in {line}");
            cells[0].to_owned()
        })
        .collect()
}

#[test]
fn the_operator_blocks_lists_and_unblocks_principals() {
    let world = World::new();
    let operator = world.person();
    let (first, second) = (principal(), principal());
    assert_eq!(listed(&operator), Vec::<String>::new());

    // Neither has been seen: its tokens may not have reached broker yet.
    assert_eq!(
        operator.run(&["block", "add", &first, "--operator"]).ok(),
        format!("blocked Principal {first}\n")
    );
    operator.run(&["block", "add", &second, "--operator"]).ok();
    assert_eq!(listed(&operator), [first.clone(), second.clone()]);

    assert_eq!(
        operator
            .run(&["block", "remove", &first, "--operator"])
            .ok(),
        format!("no longer blocks Principal {first}\n")
    );
    assert_eq!(listed(&operator), [second]);
}

#[test]
fn a_malformed_principal_is_refused_and_a_repeated_one_is_told() {
    let world = World::new();
    let operator = world.person();
    let someone = principal();
    let upper = someone.to_uppercase();
    for wrong in [
        "child",
        upper.as_str(),
        "00000000-0000-1000-8000-000000000000",
    ] {
        for command in ["add", "remove"] {
            assert_eq!(
                operator
                    .run(&["block", command, wrong, "--operator"])
                    .failed(1),
                "refused: a Principal is a UUIDv4, in lowercase.\n",
                "{command} {wrong}"
            );
        }
    }
    assert_eq!(
        operator
            .run(&["block", "remove", &someone, "--operator"])
            .failed(1),
        format!("refused: Principal {someone} is not Blocked.\n")
    );
    operator.run(&["block", "add", &someone, "--operator"]).ok();
    let again = operator
        .run(&["block", "add", &someone, "--operator"])
        .failed(1);
    assert!(
        again.starts_with(&format!(
            "refused: Principal {someone} is already Blocked, since "
        )),
        "{again}"
    );
    assert_eq!(listed(&operator), [someone]);
}

#[test]
fn blocks_are_kept_across_a_restart() {
    let mut world = World::new();
    let someone = principal();
    world
        .person()
        .run(&["block", "add", &someone, "--operator"])
        .ok();
    world.stop();
    world.start(forge_broker::Limits::default());
    assert_eq!(listed(&world.person()), [someone]);
}

/// Every command a token holder might run, each with a vendor Session too, so that nothing stops
/// it before the daemon reads its token.
const COMMANDS: [&[&str]; 8] = [
    &["register"],
    &["register", "--name", "child"],
    &["participants"],
    &["send", "planner"],
    &["inbox"],
    &["read", "c1"],
    &["reply", "c1.1"],
    &["wait", "--timeout", "1s"],
];

#[track_caller]
fn assert_blocked(holder: &Caller) {
    for command in COMMANDS {
        let ran = holder.run_input(command, "Hello.");
        assert_eq!(
            (ran.code, ran.stderr),
            (
                5,
                "token refused: the Identity Token was refused: its Principal is Blocked.\n\
             next: tell your user. Do not register again.\n"
                    .to_owned()
            ),
            "{command:?}"
        );
    }
}

#[test]
fn a_blocked_principals_tokens_are_refused_at_once_on_both_sockets_until_unblocked() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let operator = world.person();
    world.participant("planner");
    let someone = principal();
    let token = issuer.token(&someone);
    let holder = world.token_holder(&token);
    holder.run(&["register", "--name", "child"]).ok();

    operator.run(&["block", "add", &someone, "--operator"]).ok();
    let with_session = |caller: Caller| {
        caller
            .env("AI_AGENT", "claude-code_2-1-333_agent")
            .env("CLAUDE_CODE_SESSION_ID", "s-child")
    };
    assert_blocked(&with_session(world.token_holder(&token)));
    assert_blocked(&with_session(
        world.person().env("FORGE_IDENTITY", token.as_str()),
    ));

    // Its Participant was not Retired, and its history stays readable.
    let shown = operator.run(&["participants", "child"]).ok();
    assert!(shown.contains(&someone), "{shown}");
    assert!(!shown.to_lowercase().contains("retired"), "{shown}");

    operator
        .run(&["block", "remove", &someone, "--operator"])
        .ok();
    assert_eq!(
        holder.run(&["register"]).ok(),
        "registered as child (already)\n"
    );
}

#[test]
fn an_unknown_principal_blocked_ahead_cannot_register() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    world
        .person()
        .run(&["block", "add", &someone, "--operator"])
        .ok();
    let refused = world
        .token_holder(&issuer.token(&someone))
        .run(&["register", "--name", "child"])
        .failed(5);
    assert!(refused.contains("its Principal is Blocked"), "{refused}");
    assert!(!world.person().run(&["participants"]).ok().contains("child"));
}

#[test]
fn every_block_command_is_the_operators_and_refused_to_participants_and_token_holders() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    let commands: [&[&str]; 3] = [
        &["block", "add", &someone],
        &["block", "list"],
        &["block", "remove", &someone],
    ];
    let token = issuer.token(&principal());
    for command in commands {
        assert_eq!(
            world.person().run(command).failed(1),
            "refused: block is the Operator's, and needs --operator.\n",
            "{command:?}"
        );
        let mut as_operator = command.to_vec();
        as_operator.push("--operator");
        for participant in [
            world.claude("s1"),
            world.person().env("AI_AGENT", "anything"),
        ] {
            assert_eq!(
                participant.run(&as_operator).failed(1),
                "refused: --operator is for people, and AI_AGENT is set.\n",
                "{command:?}"
            );
        }
        // A token holder, on the Restricted Socket and on broker.sock.
        for holder in [
            world.token_holder(&token),
            world.person().env("FORGE_IDENTITY", token.as_str()),
        ] {
            let refused = holder.run(&as_operator).failed(1);
            assert!(
                refused.contains("not for a token holder"),
                "{command:?}: {refused}"
            );
        }
        // The Restricted Socket without a token: no Operator is served there.
        let reached = world
            .token_holder(&token)
            .without_env("FORGE_IDENTITY")
            .run(&as_operator)
            .failed(5);
        assert!(
            reached.starts_with("no identity: "),
            "{command:?}: {reached}"
        );
    }
    assert_eq!(listed(&world.person()), Vec::<String>::new());
}
