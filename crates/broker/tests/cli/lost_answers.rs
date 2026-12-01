//! Answers that do not arrive.
use crate::support::{Proxy, World, short};
use broker::{Build, Limits};
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
};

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
         next: run the same command again; if this one was done, it only prints your Name.\n"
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
        .strip_prefix("next: broker ")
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
         next: broker read c1 (1 unread)\n"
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

/// Passes one request to the daemon and its answer back, and returns both.
fn record(listener: &UnixListener, daemon: &Path) -> (String, String) {
    let (mut client, _) = listener.accept().unwrap();
    let request = read_request(&mut client);
    let answer = post(daemon, &request);
    client.write_all(answer.as_bytes()).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    (request, answer)
}

#[track_caller]
fn refused_as_other_content(world: &World, request: &str, from: &str, to: &str) {
    // Of the same length, so that the header stays right.
    assert_eq!(from.len(), to.len());
    let changed = request.replace(from, to);
    assert_ne!(changed, request);
    let refused = post(&world.socket(), &changed);
    assert!(refused.starts_with("HTTP/1.1 422 "), "{to}: {refused}");
    assert!(
        refused.contains("already stored with other content"),
        "{to}: {refused}"
    );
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
         next: broker inbox\n"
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

fn body(message: &str) -> &str {
    message.split_once("\r\n\r\n").unwrap().1
}

fn read_request(stream: &mut UnixStream) -> String {
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "the request is cut off");
        request.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8(request.clone()).unwrap();
        let length = text
            .split_once("\r\n\r\n")
            .map(|(head, body)| (head.to_lowercase(), body.len()));
        if let Some((head, length)) = length
            && head.contains(&format!("content-length: {length}"))
        {
            return text.replacen("\r\n", "\r\nconnection: close\r\n", 1);
        }
    }
}

fn post(socket: &Path, request: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}
