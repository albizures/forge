//! A token-bound Participant taken back by a new process with its Principal's token, and what a host
//! Session may do to it.
use crate::support::{Caller, TestIssuer, World, post, principal};

/// A World on the Restricted Socket in which a token holder is bound as `child`, and `planner`, a
/// host Session, has asked it something in c1. Returns the Principal too.
fn bound() -> (World, TestIssuer, String, Caller) {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    world
        .token_holder(&issuer.token(&someone))
        .run(&["register", "--name", "child"])
        .ok();
    let planner = world.participant("planner");
    planner.request("child", "Review it.");
    (world, issuer, someone, planner)
}

/// What `participants child` shows of its Session periods.
fn periods(world: &World) -> Vec<String> {
    let listed = world.person().run(&["participants", "child"]).ok();
    listed
        .lines()
        .skip_while(|line| !line.starts_with("SESSION"))
        .skip(1)
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_new_process_with_the_principals_token_takes_its_participant_back() {
    let (world, issuer, someone, planner) = bound();
    let before = periods(&world);
    assert_eq!(before.len(), 1, "{before:?}");
    // Started again: a new process, in a new Place, with a new token for the same Principal.
    let again = world.token_holder(&issuer.token(&someone));
    assert_eq!(
        again.run(&["register"]).ok(),
        "registered as child (already)\n"
    );
    assert_eq!(
        again.run(&["register", "--name", "child"]).ok(),
        "registered as child (already)\n"
    );
    // The same Participant, in its one Session period, and its Conversation and Call carry on.
    assert_eq!(periods(&world).len(), 1, "{:?}", periods(&world));
    assert_eq!(
        planner.run_input(&["send", "c1"], "Any news?").ok(),
        "sent c1.2 to child\nchild is not waiting and takes no Notices; it will see this only when it next checks.\n"
    );
}

#[test]
fn a_bound_principal_cannot_rename_or_take_another_participant() {
    let (world, issuer, someone, _planner) = bound();
    let again = world.token_holder(&issuer.token(&someone));
    assert_eq!(
        again.run(&["register", "--name", "other"]).failed(1),
        "refused: this Session is already child. There is no renaming.\n"
    );
    for flag in ["--continue", "--replace"] {
        for name in ["child", "planner"] {
            let refused = again.run(&["register", flag, name]).failed(1);
            assert_eq!(
                refused,
                "refused: a token holder is only ever the Participant its token is bound to, so --continue and --replace are not for it.\n\
                 next: forge-broker register\n"
            );
        }
    }
    let listed = world.person().run(&["participants"]).ok();
    assert!(!listed.contains("other"), "{listed}");
    assert_eq!(periods(&world).len(), 1);
}

#[test]
fn a_host_session_cannot_continue_a_bound_participant() {
    let (world, issuer, someone, _planner) = bound();
    assert_eq!(
        world
            .claude("s9")
            .run(&["register", "--continue", "child"])
            .failed(1),
        "refused: child is bound to an Identity Token, and only a process holding it acts as child. \
         To take the Name from it: forge-broker register --replace child\n"
    );
    // child is untouched, and its token holder still acts as it.
    assert_eq!(periods(&world).len(), 1);
    assert_eq!(
        world
            .token_holder(&issuer.token(&someone))
            .run(&["register"])
            .ok(),
        "registered as child (already)\n"
    );
}

#[test]
fn a_host_session_taking_a_bound_participants_name_is_not_told_to_continue_it() {
    let (world, _issuer, _someone, _planner) = bound();
    let refused = world
        .claude("s9")
        .run(&["register", "--name", "child"])
        .failed(1);
    assert!(
        refused.starts_with("refused: child is taken, last seen "),
        "{refused}"
    );
    assert!(
        refused.ends_with(", and bound to an Identity Token. Choose another Name.\n"),
        "{refused}"
    );
    assert!(!refused.contains("--continue"), "{refused}");
}

#[test]
fn a_host_session_replacing_a_bound_participant_retires_it_and_its_principal() {
    let (world, issuer, someone, _planner) = bound();
    let host = world.claude("s9");
    let replaced = host.run(&["register", "--replace", "child"]).ok();
    assert!(
        replaced.starts_with("registered as child, a new Participant; the old child is Retired\n"),
        "{replaced}"
    );
    let token = issuer.token(&someone);
    let holder = world.token_holder(&token);
    std::fs::write(world.root().join("work/note.md"), "Still here.\n").unwrap();
    for args in [
        &["register"][..],
        &["register", "--name", "child"],
        &["participants"],
        &["inbox"],
        &["read", "c1"],
        &["wait", "--timeout", "1s"],
        &["send", "planner", "--file", "note.md"],
    ] {
        let refused = holder.run(args).failed(5);
        assert!(
            refused.starts_with("participant retired: child was Retired at "),
            "{args:?}: {refused}"
        );
    }
    // Every route refuses it, whatever the request.
    for path in [
        "/register",
        "/status",
        "/participants",
        "/send",
        "/inbox",
        "/read",
        "/mark-read",
        "/reply",
        "/wait",
        "/trust/list",
    ] {
        let request = format!(
            "POST {path} HTTP/1.1\r\nhost: broker\r\ncontent-type: application/json\r\n\
             authorization: Bearer {token}\r\nx-broker-protocol: {}\r\nconnection: close\r\n\
             content-length: 2\r\n\r\n{{}}",
            forge_broker::Build::current().protocol,
        );
        for socket in [world.restricted_socket(), world.socket()] {
            let answer = post(&socket, &request);
            assert!(
                answer.contains(r#""word":"participant-retired""#),
                "{path}: {answer}"
            );
        }
    }
    // Also through the main socket.
    let refused = world
        .person()
        .env("FORGE_IDENTITY", issuer.token(&someone))
        .run(&["register"])
        .failed(5);
    assert!(refused.starts_with("participant retired: "), "{refused}");
    // The host Session holds the Name now.
    assert_eq!(
        host.run(&["register"]).ok(),
        "registered as child (already)\n"
    );
}
