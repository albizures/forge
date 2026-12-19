//! A token holder takes full part in Conversations as its Participant, on either socket.
use crate::support::{Caller, TestIssuer, World, principal};

/// A token holder registered under this Name, on the Restricted Socket.
#[track_caller]
fn registered(world: &World, issuer: &TestIssuer, name: &str) -> Caller {
    let holder = world.token_holder(&issuer.token(&principal()));
    holder.run(&["register", "--name", name]).ok();
    holder
}

#[test]
fn a_token_holder_sends_reads_replies_and_waits_as_its_participant() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let parent = world.participant("parent");
    let child = registered(&world, &issuer, "child");
    parent.request("child", "Review it.");
    let inbox = child.run(&["inbox"]).ok();
    assert!(inbox.starts_with("you are child\n"), "{inbox}");
    assert!(inbox.contains("c1.1"), "{inbox}");
    let read = child.run(&["read", "c1"]).ok();
    assert!(read.contains("Request from parent"), "{read}");
    assert!(read.contains("Review it."), "{read}");
    // Read once: its Read Position moved.
    assert!(
        child
            .run(&["read", "c1"])
            .ok()
            .starts_with("nothing unread in c1"),
        "read again"
    );
    assert_eq!(
        child.run_input(&["reply", "c1.1"], "Done.").ok(),
        "replied c1.2 to c1.1 (ok); this is final\n\
         parent is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker inbox\n"
    );
    let waited = parent.run(&["wait", "c1.1", "--timeout", "5s"]).ok();
    assert!(waited.contains("c1.2"), "{waited}");
    // It asks too, and is told how to wait as a token holder.
    assert_eq!(
        child.run_input(&["send", "c1", "--request"], "Next?").ok(),
        "sent c1.3 to parent as a Request\n\
         parent is not waiting and takes no Notices; it will see this only when it next checks.\n\
         next: forge-broker wait c1.3 --timeout 30m (in the background if you can)\n"
    );
    parent.run(&["read", "c1"]).ok();
    parent.run_input(&["reply", "c1.3"], "Nothing.").ok();
    let waited = child.run(&["wait", "c1.3", "--timeout", "5s"]).ok();
    assert!(waited.contains("c1.4"), "{waited}");
    let listed = child.run(&["participants"]).ok();
    assert!(
        listed.lines().any(|line| line.starts_with("child ")),
        "{listed}"
    );
    assert!(
        listed.lines().any(|line| line.starts_with("parent ")),
        "{listed}"
    );
}

#[test]
fn on_the_main_socket_a_token_holder_is_its_participant_whatever_session_it_runs_in() {
    let issuer = TestIssuer::new();
    let world = World::new();
    world.trust(&issuer);
    let token = issuer.token(&principal());
    // In a Claude Code Session on the host, which it does not name.
    let child = world
        .claude("session-of-the-shell")
        .env("FORGE_IDENTITY", &token);
    child.run(&["register", "--name", "child"]).ok();
    let parent = world.participant("parent");
    parent.request("child", "Review it.");
    assert!(child.run(&["inbox"]).ok().starts_with("you are child\n"));
    child.run(&["read", "c1"]).ok();
    child.run_input(&["reply", "c1.1"], "Done.").ok();
    child.send("parent", "And more.");
    let waited = child.run(&["wait", "--timeout", "1s"]);
    assert_eq!(waited.code, 3, "{waited:?}");
    assert!(waited.stdout.starts_with("timeout: "), "{waited:?}");
    child.run(&["participants"]).ok();
    // The Session it runs in was never registered.
    let refused = world
        .claude("session-of-the-shell")
        .run(&["inbox"])
        .failed(5);
    assert!(refused.starts_with("not registered: "), "{refused}");
}

#[test]
fn after_clear_or_a_restart_the_token_is_still_the_same_participant() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    world
        .token_holder(&token)
        .env("AI_AGENT", "claude-code_2-1-333_agent")
        .env("CLAUDE_CODE_SESSION_ID", "before-clear")
        .run(&["register", "--name", "child"])
        .ok();
    world.participant("parent").send("child", "Still there?");
    // Another vendor Session, and another process, with no register in between.
    let again = world
        .token_holder(&token)
        .env("AI_AGENT", "pi")
        .env("PI_SESSION_ID", "after-restart");
    let inbox = again.run(&["inbox"]).ok();
    assert!(inbox.starts_with("you are child\n"), "{inbox}");
    assert!(inbox.contains("c1"), "{inbox}");
}

/// A request to the socket at this path, with this body and these extra header lines.
fn raw(path: &str, headers: &str, body: &serde_json::Value) -> String {
    let body = body.to_string();
    format!(
        "POST {path} HTTP/1.1\r\nhost: broker\r\ncontent-type: application/json\r\n\
         x-broker-protocol: {}\r\n{headers}connection: close\r\ncontent-length: {}\r\n\r\n{body}",
        forge_broker::Build::current().protocol,
        body.len()
    )
}

#[test]
fn a_body_naming_a_session_or_the_operator_is_refused_with_a_token() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    let holder = world.token_holder(&token);
    holder.run(&["register", "--name", "child"]).ok();
    world.participant("parent").send("child", "Hello.");
    let bearer = format!("authorization: Bearer {token}\r\n");
    let session = serde_json::json!({"vendor": "claude", "id": "session-of-parent"});
    for socket in [world.restricted_socket(), world.socket()] {
        let answer = crate::support::post(
            &socket,
            &raw("/inbox", &bearer, &serde_json::json!({"session": session})),
        );
        assert!(answer.starts_with("HTTP/1.1 422 "), "{answer}");
        assert!(
            answer.contains("both an Identity Token and a Session"),
            "{answer}"
        );
        let read = serde_json::json!({"reader": {"session": session}, "what": {"unread": 1}});
        let answer = crate::support::post(&socket, &raw("/read", &bearer, &read));
        assert!(
            answer.contains("both an Identity Token and a Session"),
            "{answer}"
        );
        let read = serde_json::json!({"reader": "operator", "what": {"from": {"conversation": 1, "number": 1}}});
        let answer = crate::support::post(&socket, &raw("/read", &bearer, &read));
        assert!(
            answer.contains("--operator is not for a token holder"),
            "{answer}"
        );
    }
    // Through the CLI too, from a shell that is no agent's.
    let refused = holder.run(&["read", "c1", "--operator"]).failed(1);
    assert_eq!(
        refused,
        "refused: --operator is not for a token holder, who reads only as its own Participant.\n"
    );
    // Without a body Session, the same request is the token holder's own.
    let answer = crate::support::post(
        &world.restricted_socket(),
        &raw("/inbox", &bearer, &serde_json::json!({})),
    );
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    assert!(answer.contains(r#""name":"child""#), "{answer}");
}

#[test]
fn a_parent_waiting_on_a_token_bound_child_times_out_rather_than_finding_no_session() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    registered(&world, &issuer, "child");
    let parent = world.participant("parent");
    let sent = parent
        .run_input(&["send", "child", "--request"], "Review it.")
        .ok();
    assert!(!sent.contains("no current Session"), "{sent}");
    let waited = parent.run(&["wait", "c1.1", "--timeout", "1s"]);
    assert_eq!(waited.code, 3, "{waited:?}");
    assert!(
        waited.stdout.starts_with("timeout: ") && waited.stdout.contains("child was last seen"),
        "{waited:?}"
    );
    let inbox = parent.run(&["inbox"]).ok();
    assert!(!inbox.contains("no current Session"), "{inbox}");
}

#[test]
fn every_token_request_counts_as_its_participant_being_seen() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let directory = world.root().join("work/place");
    std::fs::create_dir(&directory).unwrap();
    let zed = world
        .token_holder(&issuer.token(&principal()))
        .in_directory(&directory);
    zed.run(&["register", "--name", "zed"]).ok();
    let abe = world.participant("abe");
    let names = |listed: &str| -> Vec<String> {
        listed
            .lines()
            .skip(1)
            .map(|line| line.split_whitespace().next().unwrap().to_owned())
            .collect()
    };
    // Seen last first.
    assert_eq!(
        names(&world.person().run(&["participants"]).ok()),
        ["abe", "zed"]
    );
    // Listing Participants names no Session, and still counts.
    let listed = zed.run(&["participants"]).ok();
    assert_eq!(names(&listed), ["zed", "abe"], "{listed}");
    let zed_row = listed.lines().nth(1).unwrap();
    assert!(
        zed_row.ends_with(directory.canonicalize().unwrap().to_str().unwrap()),
        "{listed}"
    );
    abe.run(&["inbox"]).ok();
    assert_eq!(
        names(&world.person().run(&["participants"]).ok()),
        ["abe", "zed"]
    );
}

#[test]
fn participants_marks_token_bound_participants_and_shows_the_principal_of_one() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    world
        .token_holder(&issuer.token(&someone))
        .run(&["register", "--name", "child"])
        .ok();
    world.participant("host");
    let listed = world.person().run(&["participants"]).ok();
    let row = |name: &str| -> Vec<String> {
        let line = listed
            .lines()
            .find(|line| line.starts_with(&format!("{name} ")))
            .unwrap_or_else(|| panic!("{listed}"));
        line.split_whitespace().map(str::to_owned).collect()
    };
    assert_eq!(row("child")[1], "token", "{listed}");
    assert_eq!(row("host")[1], "claude", "{listed}");
    let shown = world.person().run(&["participants", "child"]).ok();
    assert!(
        shown.contains(&format!("\nbound to Principal {someone}\n")),
        "{shown}"
    );
    let shown = world.person().run(&["participants", "host"]).ok();
    assert!(!shown.contains("Principal"), "{shown}");
}
