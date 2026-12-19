//! What an agent whose Session takes Notices is told instead of to `wait`.
use crate::support::{Caller, Proxy, TestIssuer, World, principal};

const TAKEN: &str = "you are planner, and take Notices: new mail will wake you\n\n";

const NOT_TAKEN: &str = "you are planner\n\n";

/// Has an adapter ask for this Session's Notices, as whoever holds this Session.
#[track_caller]
fn take_notices(caller: &Caller, session: &str) {
    let asked = caller.run(&["notices", "--session", session]);
    assert!(matches!(asked.code, 0 | 3), "{asked:?}");
}

#[test]
fn inbox_says_that_mail_wakes_a_session_that_takes_notices() {
    let world = World::new();
    let planner = world.participant("planner");
    world.participant("fixer");
    let listed = planner.run(&["inbox"]).ok();
    assert!(listed.starts_with(NOT_TAKEN), "{listed}");
    take_notices(&world.person(), "claude:session-of-planner");
    let listed = planner.run(&["inbox"]).ok();
    assert!(listed.starts_with(TAKEN), "{listed}");
    assert!(listed.ends_with("\nyou await a Reply: none\n"), "{listed}");

    planner.request("fixer", "Which branch?");
    let listed = planner.run(&["inbox"]).ok();
    assert!(
        listed.contains("\nyou await a Reply: you will be given Notice of it\n  c1.1  fixer  "),
        "{listed}"
    );
    assert!(!listed.contains("forge-broker wait"), "{listed}");
}

#[test]
fn send_says_that_a_session_that_takes_notices_need_not_wait() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    take_notices(&world.person(), "claude:session-of-planner");
    let pi = world.pi("b");
    pi.run(&["register", "--name", "second"]).ok();
    take_notices(&world.person(), "pi:b");
    let request = |caller: &Caller, target: &str| {
        let sent = caller.run_input(&["send", target, "--request"], "Review it.");
        sent.ok().lines().last().unwrap().to_owned()
    };
    for (caller, conversation, how) in [
        (&planner, "c1", "(run in the background)"),
        (&pi, "c2", "(in the foreground)"),
    ] {
        let hint = |number: u32| {
            format!(
                "nothing to wait for; you will be given Notice of the Reply. To hear also if none comes: \
                 forge-broker wait {conversation}.{number} --timeout 30m {how}"
            )
        };
        assert_eq!(request(caller, "fixer"), format!("next: {}", hint(1)));
        let sent = caller.run_input(&["send", conversation], "And that.").ok();
        assert!(!sent.contains("next: "), "{sent}");
        // What is unread comes first.
        fixer.send(conversation, "Later.");
        assert_eq!(
            request(caller, conversation),
            format!(
                "next: forge-broker read {conversation} (1 unread). Beyond that, {}",
                hint(4)
            )
        );
    }
}

#[test]
fn read_says_that_a_session_that_takes_notices_hears_of_the_answer() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    fixer.request("planner", "Review it.");
    take_notices(&world.person(), "claude:session-of-planner");
    let expected = "\nnext: do it, then forge-broker reply c1.1; to ask first, forge-broker send c1; \
                    you will be given Notice of the answer\n";
    for _ in ["unread", "nothing unread"] {
        let read = planner.run(&["read", "c1"]).ok();
        assert!(read.ends_with(expected), "{read}");
    }
    // To its sender this says nothing, and the Operator is no Session.
    let read = world.person().run(&["read", "c1", "--operator"]).ok();
    assert!(!read.contains("next: "), "{read}");
}

/// Asserts which hints `inbox`, `send --request` and `read` print for planner, who owes the Reply to
/// `c1.1`.
#[track_caller]
fn assert_hints(planner: &Caller, takes_notices: bool) {
    let listed = planner.run(&["inbox"]).ok();
    let first = if takes_notices { TAKEN } else { NOT_TAKEN };
    assert!(listed.starts_with(first), "{listed}");
    let sent = planner.run_input(&["send", "fixer", "--request"], "Which branch?");
    let sent = sent.ok();
    let says = sent.contains("\nnext: nothing to wait for; you will be given Notice of the Reply.");
    assert_eq!(says, takes_notices, "{sent}");
    assert!(sent.contains("forge-broker wait c"), "{sent}");
    let read = planner.run(&["read", "c1"]).ok();
    let says = read.ends_with("; you will be given Notice of the answer\n");
    assert_eq!(says, takes_notices, "{read}");
    assert_eq!(
        read.contains("forge-broker wait c1 "),
        !takes_notices,
        "{read}"
    );
}

#[test]
fn the_hints_are_for_the_calling_session_and_not_for_others_on_its_token() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    let holder = world.token_holder(&token);
    holder.run(&["register", "--name", "planner"]).ok();
    world.participant("fixer").request("planner", "Review it.");
    take_notices(&holder, "claude:one");
    let host = world.person().env("FORGE_IDENTITY", &token);
    for holder in [holder, host] {
        let claude = holder.env("AI_AGENT", "claude-code_2-1-333_agent");
        let in_session = |id: &str| claude.clone().env("CLAUDE_CODE_SESSION_ID", id);
        assert_hints(&in_session("one"), true);
        // One that shares the token, one that the broker can't know, and one without a vendor.
        assert_hints(&in_session("two"), false);
        assert_hints(&in_session("not a session ID"), false);
        assert_hints(&claude, false);
        assert_hints(&in_session("one").without_env("AI_AGENT"), false);
        assert_hints(&in_session("one").env("AI_AGENT", "someone"), false);
    }
    // The same Session beside no token is another caller.
    let planner = world.claude("one");
    planner.run(&["register", "--name", "another"]).ok();
    let listed = planner.run(&["inbox"]).ok();
    assert!(listed.starts_with("you are another\n"), "{listed}");
}

#[test]
fn a_session_is_hinted_as_long_as_the_broker_remembers_it() {
    let world = World::without_signs();
    let planner = world.participant("planner");
    world.participant("fixer").request("planner", "Review it.");
    assert_hints(&planner, false);
    let [listen, stop] = ["--wait", "--stop"]
        .map(|flag| ["notices", "--session", "claude:session-of-planner", flag]);
    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.socket(), 0);
    let adapter = world.person().through(&socket);
    planner.run(&["read", "c1"]).ok();
    // Never answered yet, it is remembered because it listens.
    let listening = adapter.start(&listen);
    proxy.until_listening(1);
    assert_hints(&planner, true);
    adapter.run(&stop).ok();
    assert_eq!(listening.end().failed(4), "");
    assert_hints(&planner, false);
}

#[test]
fn wait_says_the_same_whether_or_not_its_session_takes_notices() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    let request = planner.request("fixer", "Which branch?");
    let timed_out = || {
        let ran = planner.run(&["wait", &request, "--timeout", "1s"]);
        assert_eq!((ran.code, ran.stderr.as_str()), (3, ""), "{ran:?}");
        ran.stdout.lines().last().unwrap().to_owned()
    };
    let again = "next: tell your user, or wait again: forge-broker wait c1.1 --timeout 1s (run in the background)";
    assert_eq!(timed_out(), again);
    take_notices(&world.person(), "claude:session-of-planner");
    assert_eq!(timed_out(), again);
    fixer.send("c1", "Of which repository?");
    assert_eq!(
        planner.run(&["wait", &request]).ok(),
        "mail: c1.2 from fixer\nnext: forge-broker read c1\n"
    );
}
