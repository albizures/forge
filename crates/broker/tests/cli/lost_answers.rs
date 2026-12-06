//! Answers that do not arrive.
use crate::support::{
    Proxy, Ran, World, body, herdr::claude, post, record, refused_as_other_content, short,
};
use forge_broker::{Build, Limits};
use std::{os::unix::net::UnixListener, path::Path};

#[test]
fn a_retry_finds_what_the_first_attempt_did() {
    let world = World::new();
    let socket = world.root().join("proxy.sock");
    let proxy = Proxy::start(&socket, &world.socket(), 1);
    let agent = world.claude("s1").env("BROKER_SOCKET", &socket);
    let output = agent.run(&["register", "--name", "planner"]).ok();
    assert!(output.starts_with("registered as planner"), "{output}");
    assert_eq!(proxy.requests(), 2);
}

#[test]
fn a_change_whose_answer_is_lost_is_unknown_and_never_failed() {
    let world = World::new();
    let socket = world.root().join("proxy.sock");
    let _proxy = Proxy::start(&socket, &world.socket(), usize::MAX);
    let agent = world.claude("s1").env("BROKER_SOCKET", &socket);
    assert_eq!(
        agent
            .run_with(short(), &["register", "--name", "planner"])
            .failed(7),
        "unknown: the answer to this register was lost; it may have been done.\n\
         next: forge-broker inbox; it says who you are now. Do this before registering again.\n"
    );
    world.person().run(&["agents", "planner"]).ok();
}

#[test]
fn a_retry_that_meets_another_protocol_leaves_the_result_unknown() {
    let world = World::new();
    let mut upgraded = World::without_daemon();
    upgraded.start_build(
        Limits::default(),
        Build {
            protocol: 2,
            ..Build::current()
        },
    );
    let socket = world.root().join("proxy.sock");
    let daemons = [world.socket(), upgraded.socket()];
    let _proxy = Proxy::route(&socket, 1, move |before| daemons[before.min(1)].clone());
    let failed = world
        .claude("s1")
        .env("BROKER_SOCKET", &socket)
        .run(&["register", "--name", "planner"])
        .failed(7);
    assert!(failed.starts_with("unknown: "), "{failed}");
    world.person().run(&["agents", "planner"]).ok();
}

#[test]
fn a_listing_whose_answer_is_lost_is_only_unavailable() {
    let world = World::new();
    let socket = world.root().join("proxy.sock");
    let _proxy = Proxy::start(&socket, &world.socket(), usize::MAX);
    let failed = world
        .person()
        .env("BROKER_SOCKET", &socket)
        .run_with(short(), &["agents"])
        .failed(6);
    assert!(failed.starts_with("broker unavailable: "), "{failed}");
}

/// Registers through a proxy that loses the first answer, and has another Session do this before
/// the second attempt.
fn register_twice(world: &World, session: &str, args: &[&str], meanwhile: Vec<&str>) -> Ran {
    let socket = world.root().join(format!("proxy-{session}.sock"));
    let daemon = world.socket();
    let later = world.claude("later");
    let meanwhile: Vec<String> = meanwhile.into_iter().map(str::to_owned).collect();
    let proxy = Proxy::route(&socket, 1, move |before| {
        if before == 1 && !meanwhile.is_empty() {
            let args: Vec<&str> = meanwhile.iter().map(String::as_str).collect();
            later.run(&args).ok();
        }
        daemon.clone()
    });
    let ran = world
        .claude(session)
        .env("BROKER_SOCKET", &socket)
        .run(args);
    assert!(proxy.requests() >= 2, "{ran:?}");
    ran
}

#[test]
fn a_takeover_that_comes_again_takes_nothing_from_a_later_holder() {
    for (takeover, said) in [
        (
            "--continue",
            "registered as reviewer, continuing it\nSession session-of-reviewer is displaced (last seen ",
        ),
        (
            "--replace",
            "registered as reviewer, a new Agent; the old reviewer is Retired\n\
             Session session-of-reviewer is unregistered (last seen ",
        ),
    ] {
        for later in ["--continue", "--replace"] {
            let world = World::new();
            world.agent("reviewer");
            world.agent("planner");
            let meanwhile = vec!["register", later, "reviewer"];
            let again = ["register", takeover, "reviewer"];
            // Having another Name until then, which it is also told again.
            world
                .claude("mine")
                .run(&["register", "--name", "mine"])
                .ok();
            let ran = register_twice(&world, "mine", &again, meanwhile).ok();
            assert!(ran.starts_with(said), "{ran}");
            let kept = "mine keeps its Name and has no current Session\nnext: forge-broker inbox\n";
            assert!(ran.ends_with(kept), "{ran}");
            world.claude("later").run(&["inbox"]).ok();
            let lost = world.claude("mine").run(&["inbox"]).failed(5);
            assert!(!lost.is_empty());
            world
                .claude("session-of-planner")
                .run_input(&["send", "reviewer"], "To the later one.")
                .ok();
            let inbox = world.claude("later").run(&["inbox"]).ok();
            assert!(inbox.contains("To the later one."), "{inbox}");
        }
    }
}

#[test]
fn a_takeover_that_changed_nothing_changes_nothing_later() {
    let world = World::new();
    world.agent("reviewer");
    let args = ["register", "--continue", "reviewer"];
    let ran = register_twice(&world, "session-of-reviewer", &args, args.to_vec()).ok();
    assert_eq!(ran, "registered as reviewer (already)\n");
    world.claude("later").run(&["inbox"]).ok();
}

#[test]
fn a_registration_that_comes_again_is_told_the_same() {
    let world = World::new();
    let ran = register_twice(&world, "s1", &["register", "--name", "planner"], vec![]).ok();
    assert_eq!(ran, "registered as planner\nnext: forge-broker inbox\n");
    let continued = vec!["register", "--continue", "fixer"];
    let ran = register_twice(&world, "s2", &["register", "--name", "fixer"], continued).ok();
    assert_eq!(ran, "registered as fixer\nnext: forge-broker inbox\n");
    let ran = register_twice(&world, "s3", &["register"], vec![]).ok();
    assert!(ran.starts_with("registered as claude-"), "{ran}");
    let listed = world.person().run(&["agents"]).ok();
    assert_eq!(listed.matches("claude-").count(), 1, "{listed}");
}

#[test]
fn a_registration_tells_again_what_herdr_showed() {
    let world = World::new();
    let herdr = world.herdr();
    herdr.list([claude("session-of-reviewer", "w1:p1", "idle")]);
    world.agent_in_herdr("reviewer");
    let args = ["register", "--continue", "reviewer"];
    let ran = register_twice(&world, "mine", &args, vec![]).ok();
    assert!(
        ran.contains("; herdr shows it, so it may still run)"),
        "{ran}"
    );
}

#[test]
fn a_stored_registration_with_other_content_is_refused() {
    for takeover in [false, true] {
        let world = World::new();
        world.agent("another");
        world.agent("painter1");
        world.agent("painter2");
        let socket = world.root().join("recorder.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let caller = world
            .claude("session-of-nobody11")
            .env("BROKER_SOCKET", &socket);
        let args = if takeover {
            ["register", "--continue", "painter1"]
        } else {
            ["register", "--name", "printer1"]
        };
        let registering = std::thread::spawn(move || caller.run(&args));
        let (request, answer) = record(&listener, &world.socket());
        registering.join().unwrap().ok();
        assert_eq!(body(&post(&world.socket(), &request)), body(&answer));
        let wanted = if takeover {
            [
                ("\"painter1\"", "\"painter2\""),
                ("\"Continue\"", "\"Replace\" "),
            ]
        } else {
            [
                ("\"printer1\"", "\"printer2\""),
                ("\"printer1\"", "null      "),
            ]
        };
        for (from, to) in [
            ("session-of-nobody11", "session-of-another1"),
            ("\"claude\"", "\"pi\"    "),
            ("/work\"", "/wurk\""),
        ]
        .into_iter()
        .chain(wanted)
        {
            refused_as_other_content(&world, &request, from, to);
        }
    }
}

/// The check that an `unknown` send prints, as arguments.
fn check(failed: &str) -> Vec<&str> {
    check_of("send", "sending", failed)
}

fn check_of<'a>(command: &str, doing: &str, failed: &'a str) -> Vec<&'a str> {
    let (what, next) = failed.split_once('\n').unwrap();
    assert_eq!(
        what,
        format!("unknown: the answer to this {command} was lost; it may have been done.")
    );
    let (command, rest) = next
        .strip_prefix("next: forge-broker ")
        .unwrap()
        .split_once(';')
        .unwrap();
    assert_eq!(
        rest,
        format!(" it prints the Message if it was stored. Do this before {doing} again.\n")
    );
    command.split(' ').collect()
}

#[test]
fn a_message_is_stored_once_and_its_original_result_returned() {
    let world = World::new();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    planner.send("reviewer", "First.");
    for (number, (target, expected)) in [
        (
            "reviewer",
            "sent c2.1 to reviewer, opening Conversation c2\n\
             note: you also share c1 with reviewer; to continue one, send to it instead of the Name.\n\
             unknown whether reviewer was waiting for this.\n",
        ),
        ("c2", "sent c2.2 to reviewer\nunknown whether reviewer was waiting for this.\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let socket = world.root().join(format!("proxy-{number}.sock"));
        let proxy = Proxy::start(&socket, &world.socket(), 2);
        let sent = planner
            .clone()
            .env("BROKER_SOCKET", &socket)
            .run_input(&["send", target], "Hello.");
        assert_eq!(sent.ok(), expected);
        assert_eq!(proxy.requests(), 3);
    }
    let printed = reviewer.run(&["read", "c2"]).ok();
    assert_eq!(printed.matches("Hello.").count(), 2, "{printed}");
}

#[test]
fn what_happens_after_the_first_attempt_changes_nothing_in_its_result() {
    let world = World::new();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    planner.send("reviewer", "First.");
    let socket = world.root().join("proxy.sock");
    let daemon = world.socket();
    let (reads, writes) = (reviewer.clone(), planner.clone());
    let proxy = Proxy::route(&socket, 1, move |before| {
        if before == 1 {
            reads.run(&["read", "c1"]).ok();
            writes.send("c1", "Third.");
            writes.send("c1", "Fourth.");
        }
        daemon.clone()
    });
    let sent = reviewer
        .env("BROKER_SOCKET", &socket)
        .run_input(&["send", "c1"], "Second.");
    assert_eq!(
        sent.ok(),
        "sent c1.2 to planner\n\
         unknown whether planner was waiting for this.\n\
         next: forge-broker read c1 (1 unread)\n"
    );
    assert_eq!(proxy.requests(), 2);
}

#[test]
fn a_send_whose_answer_is_lost_is_unknown_and_says_how_to_check() {
    let world = World::new();
    let planner = world.agent("planner");
    world.agent("reviewer");
    let socket = world.root().join("proxy.sock");
    let _proxy = Proxy::start(&socket, &world.socket(), usize::MAX);
    let through_proxy = planner.clone().env("BROKER_SOCKET", &socket);
    for (target, reference) in [("reviewer", "c1.1"), ("c1", "c1.2")] {
        let failed = through_proxy
            .run_build_input(short(), Build::current(), &["send", target], "Hello.")
            .failed(7);
        let printed = planner.run(&check(&failed)).ok();
        assert!(
            printed.starts_with(&format!("--- {reference}  Message from planner  ")),
            "{printed}"
        );
    }
    assert_eq!(planner.send("c1", "Next."), "c1.3");
}

#[test]
fn a_send_that_may_never_have_arrived_is_unknown_too_and_the_check_tells() {
    let world = World::new();
    let planner = world.agent("planner");
    world.agent("reviewer");
    let socket = world.root().join("proxy.sock");
    // It takes the request, and nothing is behind it.
    let _proxy = Proxy::start(&socket, &world.root().join("nobody.sock"), 0);
    let failed = planner
        .clone()
        .env("BROKER_SOCKET", &socket)
        .run_build_input(short(), Build::current(), &["send", "reviewer"], "Hello.")
        .failed(7);
    let refused = planner.run(&check(&failed)).failed(1);
    assert!(
        refused.starts_with("refused: no Message ") && refused.ends_with(" was stored.\n"),
        "{refused}"
    );
}

#[test]
fn a_send_whose_retry_meets_another_protocol_is_unknown() {
    let world = World::new();
    let planner = world.agent("planner");
    world.agent("reviewer");
    let mut upgraded = World::without_daemon();
    upgraded.start_build(
        Limits::default(),
        Build {
            protocol: 2,
            ..Build::current()
        },
    );
    let socket = world.root().join("proxy.sock");
    let daemons = [world.socket(), upgraded.socket()];
    let _proxy = Proxy::route(&socket, 1, move |before| daemons[before.min(1)].clone());
    let failed = planner
        .clone()
        .env("BROKER_SOCKET", &socket)
        .run_input(&["send", "reviewer"], "Hello.")
        .failed(7);
    let printed = planner.run(&check(&failed)).ok();
    assert!(printed.starts_with("--- c1.1  "), "{printed}");
}

#[test]
fn a_send_whose_retry_is_refused_as_someone_else_is_unknown() {
    let world = World::new();
    let planner = world.agent("planner");
    world.agent("reviewer");
    // On the retry a daemon answers that does not know this Session.
    let other = World::new();
    let socket = world.root().join("proxy.sock");
    let daemons = [world.socket(), other.socket()];
    let _proxy = Proxy::route(&socket, 1, move |before| daemons[before.min(1)].clone());
    let failed = planner
        .env("BROKER_SOCKET", &socket)
        .run_input(&["send", "reviewer"], "Hello.")
        .failed(7);
    check(&failed);
}

#[test]
fn a_stored_uuid_with_other_content_is_refused() {
    let world = World::new();
    let planner = world.agent("planner");
    world.agent("reviewer");
    world.agent("another");
    world.agent("painter1");
    world.agent("painter2");
    let socket = world.root().join("recorder.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let sender = planner.clone().env("BROKER_SOCKET", &socket);
    let sending = std::thread::spawn(move || sender.run_input(&["send", "painter1"], "The body."));
    let (request, answer) = record(&listener, &world.socket());
    sending.join().unwrap().ok();

    let again = post(&world.socket(), &request);
    assert_eq!(body(&again), without_wait(body(&answer)));
    planner.send("c1", "Later.");
    for (from, to) in [
        ("The body.", "Not body."),
        ("\"painter1\"", "\"painter2\""),
        ("\"painter1\"", "\"nobody00\""),
        ("session-of-planner", "session-of-another"),
        ("\"request\":false", "\"request\": true"),
    ] {
        refused_as_other_content(&world, &request, from, to);
    }
    // Nothing more was stored.
    let printed = planner.run(&["read", "c1", "--from", "1"]).ok();
    assert_eq!(printed.matches("--- ").count(), 2, "{printed}");
    assert_eq!(planner.send("reviewer", "Hello."), "c2.1");
}

#[test]
fn a_stored_reply_is_returned_again_and_refused_with_other_content() {
    let world = World::new();
    let planner = world.agent("planner");
    let another = world.agent("another");
    for body in ["One.", "Two."] {
        planner.request("another", body);
    }
    planner.request("c1", "Three.");
    another.run(&["read", "c1"]).ok();
    let socket = world.root().join("recorder.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let replier = another.env("BROKER_SOCKET", &socket);
    let replying =
        std::thread::spawn(move || replier.run_input(&["reply", "c1.1", "--failed"], "The body."));
    let (request, answer) = record(&listener, &world.socket());
    replying.join().unwrap().ok();

    // What arrived since does not refuse what was stored.
    planner.send("c1", "Later.");
    let again = post(&world.socket(), &request);
    assert_eq!(body(&again), without_wait(body(&answer)));
    for (from, to) in [
        ("The body.", "Not body."),
        ("\"failed\"", "\"ok\"    "),
        ("\"number\":1", "\"number\":2"),
        ("\"conversation\":1", "\"conversation\":2"),
        ("session-of-another", "session-of-planner"),
    ] {
        refused_as_other_content(&world, &request, from, to);
    }
    let printed = planner.run(&["read", "c1", "--from", "1"]).ok();
    assert_eq!(printed.matches("--- ").count(), 4, "{printed}");
}

/// An answer whose repetition knows nothing of a wait, which is not stored.
fn without_wait(answer: &str) -> String {
    assert!(answer.contains("\"not_waiting\""), "{answer}");
    answer.replace("\"not_waiting\"", "\"unknown\"")
}

#[test]
fn a_reply_is_stored_once_and_its_original_result_returned() {
    let world = World::new();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    let socket = world.root().join("proxy.sock");
    let daemon = world.socket();
    let writes = planner.clone();
    let proxy = Proxy::route(&socket, 1, move |before| {
        if before == 1 {
            // Arrives between the first attempt and the second.
            writes.send("c1", "Wait.");
        }
        daemon.clone()
    });
    let replied = reviewer
        .env("BROKER_SOCKET", &socket)
        .run_input(&["reply", "c1.1"], "Done.");
    assert_eq!(
        replied.ok(),
        "replied c1.2 to c1.1 (ok); this is final\n\
         unknown whether planner was waiting for this.\n\
         next: forge-broker inbox\n"
    );
    assert_eq!(proxy.requests(), 2);
    let printed = planner.run(&["read", "c1", "--from", "1"]).ok();
    assert_eq!(printed.matches("Done.").count(), 1, "{printed}");
}

#[test]
fn a_reply_whose_answer_is_lost_is_unknown_and_says_how_to_check() {
    let world = World::new();
    let planner = world.agent("planner");
    let reviewer = world.agent("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    let reply = |socket: &Path| {
        let failed = reviewer
            .clone()
            .env("BROKER_SOCKET", socket)
            .run_build_input(short(), Build::current(), &["reply", "c1.1"], "Done.")
            .failed(7);
        reviewer.run(&check_of("reply", "replying", &failed))
    };
    let nowhere = world.root().join("nowhere.sock");
    let _proxy = Proxy::start(&nowhere, &world.root().join("nobody.sock"), 0);
    let refused = reply(&nowhere).failed(1);
    assert!(refused.ends_with(" was stored.\n"), "{refused}");
    let lossy = world.root().join("lossy.sock");
    let _proxy = Proxy::start(&lossy, &world.socket(), usize::MAX);
    let printed = reply(&lossy).ok();
    assert!(
        printed.starts_with("--- c1.2  Reply to c1.1 (ok) from reviewer  "),
        "{printed}"
    );
    // On the retry a daemon answers that does not know this Session.
    let other = World::new();
    planner.request("c1", "Again.");
    reviewer.run(&["read", "c1"]).ok();
    let socket = world.root().join("other.sock");
    let daemons = [world.socket(), other.socket()];
    let _proxy = Proxy::route(&socket, 1, move |before| daemons[before.min(1)].clone());
    let failed = reviewer
        .clone()
        .env("BROKER_SOCKET", &socket)
        .run_input(&["reply", "c1.3"], "Done.")
        .failed(7);
    let printed = reviewer.run(&check_of("reply", "replying", &failed)).ok();
    assert!(printed.starts_with("--- c1.4  Reply to c1.3 "), "{printed}");
}
