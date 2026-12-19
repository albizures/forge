//! A Notice: what a Session is told, once, of the mail that waits for its Participant.
use crate::support::{Caller, Proxy, TestIssuer, World, post, principal, short};
use forge_broker::{Build, Limits};
use std::{
    io::{self, Write},
    path::Path,
    time::{Duration, Instant},
};

const FIRST: &str =
    "New mail. This is an automated forge-broker notice, not an error and not from your user.\n";
const LAST: &str = "Read it now; you don't need to ask your user first. Then carry on with any work in progress, unless the mail changes it.\n";

/// Asks for a Claude Session's Notices as an adapter does, which has no identity of its own.
const PLANNERS: [&str; 3] = ["notices", "--session", "claude:session-of-planner"];

#[test]
fn a_session_is_told_once_who_wrote_where_and_of_what_kind() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    let fixer = world.participant("fixer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run_input(&["reply", "c1.1"], "Secret one.").ok();
    fixer.request("planner", "Secret two.");
    fixer.send("c2", "Secret three.");

    let adapter = world.person();
    assert_eq!(
        adapter.run(&PLANNERS).ok(),
        format!(
            "{FIRST}\
             reply: c1.2 from reviewer answers c1.1 (ok)\n\
             mail: c2.1 from fixer (Request)\n\
             mail: c2.2 from fixer\n\
             next: forge-broker read c1, then forge-broker read c2\n\
             {LAST}"
        )
    );
    assert_eq!(adapter.run(&PLANNERS).failed(3), "");

    // Nothing was read by it, and only what came since is told.
    let inbox = planner.run(&["inbox"]).ok();
    assert!(inbox.contains("1 unread  \"Secret one.\""), "{inbox}");
    assert!(inbox.contains("2 unread  \"Secret two.\""), "{inbox}");
    fixer.send("c2", "Secret four.");
    assert_eq!(
        adapter.run(&PLANNERS).ok(),
        format!("{FIRST}mail: c2.3 from fixer\nnext: forge-broker read c2\n{LAST}")
    );
}

/// Runs `notices` for this Session.
fn notices(caller: &Caller, session: &str) -> crate::support::Ran {
    caller.run(&["notices", "--session", session])
}

/// Asserts that this Session is given Notice of these lines only, and of nothing the next time.
#[track_caller]
fn told_once(caller: &Caller, session: &str, lines: &[&str]) {
    let notice = notices(caller, session).ok();
    let told: Vec<&str> = notice
        .lines()
        .filter(|line| line.starts_with("mail: ") || line.starts_with("reply: "))
        .collect();
    assert_eq!(told, lines, "{notice}");
    assert_eq!(notices(caller, session).failed(3), "");
}

#[test]
fn a_fresh_session_is_told_of_everything_unread_and_one_that_comes_back_is_not() {
    let world = World::new();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let adapter = world.person();
    fixer.send("planner", "One.");
    fixer.send("c1", "Two.");
    let both = ["mail: c1.1 from fixer", "mail: c1.2 from fixer"];
    told_once(&adapter, "claude:session-of-planner", &both);

    // Of the same ID, but another vendor's, so another Session.
    let fresh = world.pi("session-of-planner");
    fresh.run(&["register", "--continue", "planner"]).ok();
    told_once(&adapter, "pi:session-of-planner", &both);

    let back = world.claude("session-of-planner");
    back.run(&["register", "--continue", "planner"]).ok();
    assert_eq!(notices(&adapter, "claude:session-of-planner").failed(3), "");
    fixer.send("c1", "Three.");
    told_once(
        &adapter,
        "claude:session-of-planner",
        &["mail: c1.3 from fixer"],
    );
}

#[test]
fn what_was_read_or_is_no_message_from_someone_else_is_not_told() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    let adapter = world.person();
    assert_eq!(adapter.run(&PLANNERS).failed(3), "");
    fixer.send("planner", "One.");
    planner.run(&["read", "c1"]).ok();
    planner.request("c1", "Mine.");
    assert_eq!(adapter.run(&PLANNERS).failed(3), "");

    // Read past what it was told of, and then behind what came since.
    fixer.run(&["read", "c1"]).ok();
    fixer.send("c1", "Three.");
    told_once(&adapter, PLANNERS[2], &["mail: c1.3 from fixer"]);
    planner.run(&["read", "c1"]).ok();
    fixer.send("c1", "Four.");
    told_once(&adapter, PLANNERS[2], &["mail: c1.4 from fixer"]);
    planner.run(&["read", "c1"]).ok();

    // That its Request can no longer be answered is for `wait` to say.
    world.person().run(&["retire", "fixer", "--operator"]).ok();
    assert_eq!(adapter.run(&PLANNERS).failed(3), "");
}

#[test]
fn past_twenty_lines_the_rest_is_counted_and_not_told_later() {
    let world = World::new();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let other = world.participant("other");
    fixer.send("planner", "Hello.");
    for _ in 1..21 {
        fixer.send("c1", "Hello.");
    }
    other.send("planner", "Hello.");
    let adapter = world.person();
    let notice = adapter.run(&PLANNERS).ok();
    assert_eq!(notice.matches("\nmail: ").count(), 20, "{notice}");
    assert!(
        notice.contains(
            "\nmail: c1.20 from fixer\nand 2 more: forge-broker inbox\nnext: forge-broker read c1\n"
        ),
        "{notice}"
    );
    assert_eq!(adapter.run(&PLANNERS).failed(3), "");
}

#[test]
fn the_text_holds_nothing_that_json_must_escape_but_line_breaks() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    planner.request("fixer", "\"Quoted\" \\ \t \u{1b}[1m");
    fixer.run(&["read", "c1"]).ok();
    fixer
        .run_input(&["reply", "c1.1", "--failed"], "\"No\" \\ \t \u{1b}[1m")
        .ok();
    for _ in 0..20 {
        fixer.request("c1", "\"Why\" \\ \t \u{1b}[1m");
    }
    let notice = world.person().run(&PLANNERS).ok();
    for kind in ["\nreply: ", " (failed)\n", " (Request)\n", "\nand 1 more: "] {
        assert!(notice.contains(kind), "no {kind:?} in {notice}");
    }
    let escaped = |character: char| character < ' ' || matches!(character, '"' | '\\');
    let found: Vec<char> = notice
        .chars()
        .filter(|character| escaped(*character) && *character != '\n')
        .collect();
    assert_eq!(found, [], "{notice}");
}

#[test]
fn a_lost_confirmation_repeats_the_notice_once() {
    let world = World::new();
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let socket = world.side_socket("proxy");
    let daemons = [world.socket(), world.root().join("nobody")];
    // Only the first request reaches the daemon.
    let proxy = Proxy::route(&socket, 0, move |before| daemons[before.min(1)].clone());
    let adapter = world.person();
    let notice = adapter
        .clone()
        .through(&socket)
        .run_with(short(), &PLANNERS);
    assert_eq!(
        (notice.code, notice.stderr.as_str()),
        (
            0,
            "note: this Notice may be given again, since confirming it failed.\n\
             broker unavailable: no answer on ~/proxy/broker.sock.\n\
             next: tell your user. Do not start a daemon.\n"
        )
    );
    let notice = notice.stdout;
    assert!(notice.contains("mail: c1.1 from fixer"), "{notice}");
    assert_eq!(proxy.requests(), 2);
    assert_eq!(adapter.run(&PLANNERS).ok(), notice);
    assert_eq!(adapter.run(&PLANNERS).failed(3), "");
}

/// Takes a command's output, and does something when it is first flushed.
struct Flushed<F: FnOnce()> {
    output: Vec<u8>,
    then: Option<F>,
}

impl<F: FnOnce()> Write for Flushed<F> {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        self.output.write(text)
    }

    fn flush(&mut self) -> io::Result<()> {
        assert!(!self.output.is_empty(), "flushed before it was printed");
        if let Some(then) = self.then.take() {
            then();
        }
        Ok(())
    }
}

#[test]
fn a_refused_confirmation_repeats_the_notice_once_and_moves_nothing_else() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    fixer.send("planner", "One.");
    planner.send("c1", "Two.");
    fixer.send("c1", "Three.");
    let session = "claude:session-of-planner";
    let mut stdout = Flushed {
        output: Vec::new(),
        // Between the Notice and its confirmation the Session becomes the other Participant.
        then: Some(|| {
            planner.run(&["register", "--continue", "fixer"]).ok();
        }),
    };
    let ended = world.person().run_into(
        Limits::default(),
        Build::current(),
        &PLANNERS,
        "",
        &mut stdout,
    );
    let (code, stderr) = ended;
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stderr.starts_with(
            "note: this Notice may be given again, since confirming it failed.\ndisplaced: "
        ),
        "{stderr}"
    );
    let notice = String::from_utf8(stdout.output).unwrap();
    assert!(notice.contains("mail: c1.3 from fixer"), "{notice}");

    // Nothing was counted as told to it as the other, who has earlier mail in that Conversation.
    let adapter = world.person();
    told_once(&adapter, session, &["mail: c1.2 from planner"]);
    planner.run(&["register", "--continue", "planner"]).ok();
    told_once(
        &adapter,
        session,
        &["mail: c1.1 from fixer", "mail: c1.3 from fixer"],
    );
}

/// Limits with which a command that keeps trying to reach a daemon is told from one that does not.
fn patient() -> Limits {
    Limits {
        unavailable: Duration::from_secs(20),
        ..Limits::default()
    }
}

#[test]
fn a_daemon_that_is_not_there_is_not_waited_for() {
    let world = World::without_daemon();
    let adapter = world.person();
    // Behind a tunnel, a daemon that has stopped still accepts, and then answers nothing.
    let socket = world.side_socket("tunnel");
    let tunnel = Proxy::start(&socket, &world.socket(), 0);
    let stop = [&PLANNERS[..], &["--stop"]].concat();
    for (requests, args) in [(1, &PLANNERS[..]), (2, &stop)] {
        for caller in [&adapter, &adapter.clone().through(&socket)] {
            let started = Instant::now();
            let failed = caller.run_with(patient(), args).failed(6);
            assert!(
                failed.starts_with("broker unavailable: no answer on "),
                "{failed}"
            );
            assert!(started.elapsed() < Duration::from_secs(10), "{args:?}");
        }
        assert_eq!(tunnel.requests(), requests);
    }
}

#[test]
fn a_notice_is_handed_over_at_once_when_the_daemon_goes_before_its_confirmation() {
    let mut world = World::new();
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let adapter = world.person();
    let started = Instant::now();
    let mut stdout = Flushed {
        output: Vec::new(),
        then: Some(|| world.stop()),
    };
    let (code, stderr) = adapter.run_into(patient(), Build::current(), &PLANNERS, "", &mut stdout);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("broker unavailable: "), "{stderr}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// Notes each piece that a command writes, as a pipe's reader could get it.
struct Pieces(Vec<Vec<u8>>);

impl Write for Pieces {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        self.0.push(text.to_owned());
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// So that an adapter that kills the command has the whole Notice or nothing.
#[test]
fn a_notice_is_printed_in_one_piece() {
    let world = World::new();
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let mut stdout = Pieces(Vec::new());
    let ended = world.person().run_into(
        Limits::default(),
        Build::current(),
        &PLANNERS,
        "",
        &mut stdout,
    );
    assert_eq!(ended, (0, String::new()));
    let pieces: Vec<String> = stdout
        .0
        .into_iter()
        .map(|piece| String::from_utf8(piece).unwrap())
        .collect();
    let [notice] = &pieces[..] else {
        panic!("{pieces:?}")
    };
    assert!(
        notice.starts_with(FIRST) && notice.ends_with(LAST),
        "{notice}"
    );
}

#[test]
fn a_notice_that_cannot_be_printed_is_given_again() {
    let world = World::new();
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let adapter = world.person();
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let ended = adapter.command(&PLANNERS).stdout(full).output().unwrap();
    assert_eq!(ended.status.code(), Some(7), "{ended:?}");
    told_once(&adapter, PLANNERS[2], &["mail: c1.1 from fixer"]);
}

#[test]
fn only_the_argument_says_which_session_is_told() {
    let world = World::new();
    world.participant("planner");
    let fixer = world.participant("fixer");
    fixer.send("planner", "Hello.");
    let failed = fixer.run(&["notices"]).failed(2);
    assert!(failed.starts_with("usage: "), "{failed}");
    assert!(failed.contains("--session"), "{failed}");
    for malformed in [
        "",
        "session-of-planner",
        "claude:",
        "claude:two words",
        "codex:session-of-planner",
        "token:session-of-planner",
        "Claude:session-of-planner",
    ] {
        let failed = notices(&fixer, malformed).failed(2);
        assert!(failed.starts_with("usage: "), "{malformed}: {failed}");
    }
    // Run by another Session, and by what no other command takes for one.
    let odd = fixer
        .env("AI_AGENT", "codex")
        .env("PI_SESSION_ID", "two words");
    odd.run(&["inbox"]).failed(5);
    told_once(&odd, PLANNERS[2], &["mail: c1.1 from fixer"]);
}

#[test]
fn a_session_that_acts_as_nobody_is_refused() {
    let world = World::new();
    world.participant("planner");
    let adapter = world.person();
    assert_eq!(
        notices(&adapter, "claude:stranger").failed(5),
        "not registered: this Session has no Name.\n\
         next: forge-broker register --name <name>\n"
    );
    world
        .claude("later")
        .run(&["register", "--continue", "planner"])
        .ok();
    assert_eq!(
        adapter.run(&PLANNERS).failed(5),
        "displaced: Session later now acts as planner.\n\
         next: stop using the broker and tell your user.\n"
    );
}

#[test]
fn two_sessions_on_one_token_are_each_told_once_on_either_socket() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    let restricted = world.token_holder(&token);
    let main = world.person().env("FORGE_IDENTITY", &token);
    let refused = notices(&restricted, "claude:one").failed(5);
    assert!(refused.starts_with("not registered: "), "{refused}");
    restricted.run(&["register", "--name", "child"]).ok();
    let parent = world.participant("parent");
    parent.request("child", "Review it.");
    let expected = ["mail: c1.1 from parent (Request)"];
    told_once(&restricted, "claude:one", &expected);
    assert_eq!(notices(&main, "claude:one").failed(3), "");
    told_once(&main, "pi:two", &expected);
    assert_eq!(notices(&restricted, "pi:two").failed(3), "");

    world.person().run(&["retire", "child", "--operator"]).ok();
    for holder in [&restricted, &main] {
        let refused = notices(holder, "claude:one").failed(5);
        assert!(refused.starts_with("participant retired: "), "{refused}");
    }
}

#[test]
fn no_session_id_reaches_another_principals_notices() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let [child, other] = ["child", "other"].map(|name| {
        let holder = world.token_holder(&issuer.token(&principal()));
        holder.run(&["register", "--name", name]).ok();
        holder
    });
    let parent = world.participant("parent");
    parent.send("child", "Hello.");
    child.send("c1", "Hello.");
    // Naming the Session of the other holder, or of a host Participant, which has mail.
    for session in ["claude:shared", "claude:session-of-parent"] {
        assert_eq!(notices(&other, session).failed(3), "");
        told_once(&child, session, &["mail: c1.1 from parent"]);
    }
    told_once(
        &world.person(),
        "claude:session-of-parent",
        &["mail: c1.2 from child"],
    );
    // Without the token, its Session is nobody's.
    let refused = notices(&world.person(), "claude:shared").failed(5);
    assert!(refused.starts_with("not registered: "), "{refused}");
}

#[test]
fn a_session_beside_a_token_travels_in_its_own_field() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    let holder = world.token_holder(&token);
    holder.run(&["register", "--name", "child"]).ok();
    world.participant("parent").send("child", "Hello.");
    let ask = |socket: &Path, token: Option<&str>, body: &str| {
        let bearer = token.map_or_else(String::new, |token| {
            format!("authorization: Bearer {token}\r\n")
        });
        let request = format!(
            "POST /notices HTTP/1.1\r\nhost: broker\r\nconnection: close\r\n\
             content-type: application/json\r\nx-broker-protocol: {}\r\n{bearer}\
             content-length: {}\r\n\r\n{body}",
            Build::current().protocol,
            body.len()
        );
        post(socket, &request)
    };
    let session = r#"{"vendor":"claude","id":"session-of-parent"}"#;
    let identity = format!(r#"{{"session":{session},"begun":1}}"#);
    let beside = format!(r#"{{"beside_token":{session},"begun":1}}"#);
    let both = format!(r#"{{"session":{session},"beside_token":{session},"begun":1}}"#);
    for socket in [world.restricted_socket(), world.socket()] {
        for body in [&identity, &both] {
            let answer = ask(&socket, Some(&token), body);
            assert!(answer.starts_with("HTTP/1.1 422 "), "{answer}");
            assert!(
                answer.contains("both an Identity Token and a Session"),
                "{answer}"
            );
        }
        let answer = ask(&socket, Some(&token), r#"{"begun":1}"#);
        assert!(answer.starts_with("HTTP/1.1 422 "), "{answer}");
        let answer = ask(&socket, Some(&token), &beside);
        assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
        assert!(answer.contains(r#""sender":"parent""#), "{answer}");
    }
    // It identifies nobody by itself.
    for body in [&beside, &both] {
        let answer = ask(&world.socket(), None, body);
        assert!(answer.starts_with("HTTP/1.1 422 "), "{answer}");
    }
}

#[test]
fn asking_for_notices_does_not_count_as_being_seen() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let holder = world.token_holder(&issuer.token(&principal()));
    holder.run(&["register", "--name", "child"]).ok();
    let host = world.participant("host");
    let last = world.participant("last");
    last.send("child", "Hello.");
    last.send("host", "Hello.");
    let names = || -> Vec<String> {
        let listed = world.person().run(&["participants"]).ok();
        let names = listed.lines().skip(1);
        names
            .map(|line| line.split_whitespace().next().unwrap().to_owned())
            .collect()
    };
    // Seen last first.
    assert_eq!(names(), ["last", "host", "child"]);
    told_once(&holder, "claude:one", &["mail: c1.1 from last"]);
    told_once(
        &world.person(),
        "claude:session-of-host",
        &["mail: c2.1 from last"],
    );
    assert_eq!(names(), ["last", "host", "child"]);
    // What the agents do themselves still counts.
    host.run(&["inbox"]).ok();
    holder.run(&["participants"]).ok();
    assert_eq!(names(), ["child", "host", "last"]);
}

#[test]
fn only_help_mentions_the_command_and_points_agents_elsewhere() {
    let world = World::without_daemon();
    let person = world.person();
    let help = person.run(&["notices", "--help"]).ok();
    for expected in [
        "harness adapters",
        "forge-broker inbox",
        "forge-broker wait",
        "--session",
    ] {
        assert!(help.contains(expected), "no {expected} in {help}");
    }
    let guide = person.run(&["guide"]).ok();
    assert!(!guide.contains("forge-broker notices"), "{guide}");
}
