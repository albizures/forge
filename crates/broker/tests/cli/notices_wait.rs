//! `notices --wait`: it listens until a Notice is due, or something else ends it.
use crate::support::{Caller, Proxy, Ran, TestIssuer, World, principal, short};
use forge_broker::{Build, Limits};
use std::{
    fs::File,
    io::Read,
    net::Shutdown,
    os::{
        fd::OwnedFd,
        unix::net::{UnixListener, UnixStream},
    },
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PLAIN: [&str; 3] = ["notices", "--session", "claude:session-of-planner"];
const WAIT: [&str; 4] = [PLAIN[0], PLAIN[1], PLAIN[2], "--wait"];

const STOP: [&str; 4] = [PLAIN[0], PLAIN[1], PLAIN[2], "--stop"];

/// A way to the daemon that shows when a `notices --wait` is listening.
fn watched(world: &World) -> (Caller, Proxy) {
    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.socket(), 0);
    (world.person().through(&socket), proxy)
}

/// Runs a `notices --wait` with limits of its own.
fn start(caller: &Caller, limits: Limits) -> JoinHandle<Ran> {
    let caller = caller.clone();
    thread::spawn(move || caller.run_with(limits, &WAIT))
}

/// Limits with which it soon asks for a daemon again.
fn eager() -> Limits {
    Limits {
        again: Duration::from_millis(20),
        ..Limits::default()
    }
}

#[test]
fn it_gives_notice_of_mail_as_it_arrives_and_of_what_is_already_there() {
    let world = World::without_signs();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);
    let listening = adapter.start(&WAIT);
    proxy.until_listening(1);
    fixer.request("planner", "Secret.");
    let notice = listening.end().ok();
    assert!(
        notice.contains("\nmail: c1.1 from fixer (Request)\nnext: forge-broker read c1\n"),
        "{notice}"
    );
    // It was counted as told, and as nothing more.
    assert_eq!(adapter.run(&PLAIN).failed(3), "");
    let inbox = planner.run(&["inbox"]).ok();
    assert!(inbox.contains("1 unread  \"Secret.\""), "{inbox}");
    fixer.send("c1", "More.");
    let notice = adapter.run(&WAIT).ok();
    assert!(notice.contains("\nmail: c1.2 from fixer\n"), "{notice}");
    assert!(!notice.contains("c1.1"), "{notice}");
}

#[test]
fn it_ends_by_itself_only_after_a_timeout_that_was_given() {
    let world = World::without_signs();
    world.participant("planner");
    let adapter = world.person();
    let started = Instant::now();
    let ran = adapter.run(&[&WAIT[..], &["--timeout", "1s"]].concat());
    assert_eq!(ran.failed(3), "");
    assert!(started.elapsed() >= Duration::from_secs(1));
    let help = adapter.run(&["notices", "--help"]).ok();
    for expected in ["--wait", "--timeout", "--stop"] {
        assert!(help.contains(expected), "no {expected} in {help}");
    }
    assert!(!help.contains("[default"), "{help}");
    for args in [
        &["--timeout", "1s"][..],
        &["--wait", "--timeout", "0s"],
        &["--wait", "--stop"],
        &["--stop", "--timeout", "1s"],
    ] {
        let failed = adapter.run(&[&PLAIN[..], args].concat()).failed(2);
        assert!(failed.starts_with("usage: "), "{args:?}: {failed}");
    }
}

#[test]
fn it_waits_for_its_session_to_register_and_follows_it() {
    let world = World::without_signs();
    let sender = world.participant("sender");
    let (adapter, proxy) = watched(&world);
    let listening = adapter.start(&WAIT);
    proxy.until_listening(1);
    let planner = world.participant("planner");
    // Another takes the Participant over, whose mail is then not this Session's.
    let other = world.claude("other");
    other.run(&["register", "--name", "second"]).ok();
    other.run(&["register", "--continue", "planner"]).ok();
    sender.send("planner", "For the other.");
    planner.run(&["register", "--continue", "second"]).ok();
    sender.send("second", "For this one.");
    let notice = listening.end().ok();
    assert!(
        notice.contains("\nmail: c2.1 from sender\nnext: forge-broker read c2\n"),
        "{notice}"
    );
    // One that starts when its Session is displaced waits as well.
    other.run(&["register", "--continue", "second"]).ok();
    let listening = adapter.start(&WAIT);
    proxy.until_listening(2);
    planner.run(&["register", "--continue", "planner"]).ok();
    let notice = listening.end().ok();
    assert!(notice.contains("\nmail: c1.1 from sender\n"), "{notice}");
}

#[test]
fn a_newer_call_for_its_session_or_a_stop_ends_it() {
    let world = World::without_signs();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);
    let first = adapter.start(&WAIT);
    proxy.until_listening(1);
    let elsewhere = adapter.start(&["notices", "--session", "pi:session-of-planner", "--wait"]);
    proxy.until_listening(2);

    let second = adapter.start(&WAIT);
    assert_eq!(first.end().failed(4), "");
    proxy.until_listening(3);
    assert_eq!(adapter.run(&PLAIN).failed(3), "");
    assert_eq!(second.end().failed(4), "");

    let third = adapter.start(&WAIT);
    proxy.until_listening(4);
    assert_eq!(adapter.run(&STOP).ok(), "");
    assert_eq!(third.end().failed(4), "");
    // Nobody is listening, and what is due stays due.
    fixer.send("planner", "Hello.");
    assert_eq!(adapter.run(&STOP).ok(), "");
    let notice = adapter.run(&PLAIN).ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");

    // Another Session's was left alone, even by those.
    world
        .pi("session-of-planner")
        .run(&["register", "--continue", "planner"])
        .ok();
    let notice = elsewhere.end().ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");
    // It stops nothing for a Session that the broker does not know, either.
    let stranger = ["notices", "--session", "claude:stranger", "--stop"];
    assert_eq!(adapter.run(&stranger).ok(), "");
}

#[test]
fn only_the_same_session_of_the_same_token_holder_ends_it() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let [child, other] = ["child", "other"].map(|name| {
        let token = issuer.token(&principal());
        let holder = world.token_holder(&token);
        holder.run(&["register", "--name", name]).ok();
        token
    });
    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.restricted_socket(), 0);
    let holder = |token: &str| world.person().env("FORGE_IDENTITY", token).through(&socket);
    let one = ["notices", "--session", "claude:one", "--wait"];
    let two = ["notices", "--session", "claude:two", "--wait"];
    let ones = holder(&child).start(&one);
    proxy.until_listening(1);
    let twos = holder(&child).start(&two);
    proxy.until_listening(2);
    let others = holder(&other).start(&one);
    proxy.until_listening(3);
    // Nor does one without the token, though it names that Session.
    let stop = ["notices", "--session", "claude:one", "--stop"];
    assert_eq!(world.person().run(&stop).ok(), "");

    let parent = world.participant("parent");
    parent.send("child", "Hello.");
    for listening in [ones, twos] {
        let notice = listening.end().ok();
        assert!(notice.contains("\nmail: c1.1 from parent\n"), "{notice}");
    }
    // On either socket it is the same holder.
    let host = world.person().env("FORGE_IDENTITY", &other);
    assert_eq!(host.run(&stop).ok(), "");
    assert_eq!(others.end().failed(4), "");
}

#[test]
fn one_that_finds_the_daemon_only_after_a_newer_call_gives_way_to_it() {
    let world = World::without_signs();
    world.participant("planner");
    let (adapter, proxy) = watched(&world);
    // Each starts first, and reaches the daemon last.
    let late = |name: &str| {
        let open = Arc::new(AtomicBool::new(false));
        let gate = Arc::clone(&open);
        let (daemon, nobody) = (world.socket(), world.root().join("nobody"));
        let socket = world.side_socket(name);
        let way = Proxy::route(&socket, 0, move |_| {
            let open = gate.load(Ordering::SeqCst);
            if open { &daemon } else { &nobody }.clone()
        });
        let older = start(&world.person().through(&socket), eager());
        way.until_requests(1);
        (older, open)
    };
    let (before_wait, open) = late("before-wait");
    let newer = adapter.start(&WAIT);
    proxy.until_listening(1);
    open.store(true, Ordering::SeqCst);
    assert_eq!(before_wait.join().unwrap().failed(4), "");
    world.participant("fixer").send("planner", "Hello.");
    assert!(newer.end().ok().contains("\nmail: c1.1 from fixer\n"));

    for (name, newer, code) in [("before-plain", &PLAIN[..], 3), ("before-stop", &STOP, 0)] {
        let (older, open) = late(name);
        assert_eq!(adapter.run(newer).code, code);
        open.store(true, Ordering::SeqCst);
        assert_eq!(older.join().unwrap().failed(4), "", "{name}");
        // What came late changes nothing in whether its Session is remembered.
        world.until_taking_notices("planner", newer == PLAIN);
    }
}

#[test]
fn it_goes_on_through_a_daemon_that_is_away_for_longer_than_a_wait_would() {
    let mut world = World::new();
    let planner = world.participant("planner");
    let (adapter, proxy) = watched(&world);
    let limits = Limits {
        silence: Duration::from_millis(300),
        ..eager()
    };
    let listening = start(&adapter, limits);
    proxy.until_listening(1);
    world.stop();
    let failed = planner.run_with(limits, &["wait"]).failed(6);
    assert!(failed.starts_with("broker unavailable: "), "{failed}");
    proxy.until_requests(proxy.requests() + 5);
    world.start(Limits::default());
    world.participant("fixer").send("planner", "Hello.");
    let notice = listening.join().unwrap().ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");
}

#[test]
fn it_listens_before_any_daemon_runs_and_times_out_without_one() {
    let mut world = World::without_daemon();
    let timed = world
        .person()
        .run(&[&WAIT[..], &["--timeout", "1s"]].concat());
    assert_eq!(
        timed.failed(3),
        "note: the time is over, and the last try to listen failed.\n\
         broker unavailable: no answer on ~/broker/broker.sock.\n\
         next: tell your user. Do not start a daemon.\n"
    );
    let (adapter, proxy) = watched(&world);
    let listening = start(&adapter, eager());
    proxy.until_requests(2);
    world.start(Limits::default());
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let notice = listening.join().unwrap().ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");
}

#[test]
fn a_daemon_that_hangs_does_not_hold_it_past_its_timeout() {
    let world = World::without_daemon();
    // As a stopped process does, it accepts nothing, though a connection can be made.
    let _hanging = UnixListener::bind(world.side_socket("hanging")).unwrap();
    let adapter = world
        .person()
        .through(&world.root().join("hanging/broker.sock"));
    let started = Instant::now();
    let ran = adapter.run(&[&WAIT[..], &["--timeout", "1s"]].concat());
    let took = started.elapsed();
    let failed = ran.failed(3);
    assert!(
        failed.contains("\nbroker unavailable: no answer on ~/hanging/broker.sock."),
        "{failed}"
    );
    // Far from the 30 s for which it bears silence otherwise.
    assert!(
        (Duration::from_secs(1)..Duration::from_secs(10)).contains(&took),
        "{took:?}"
    );
}

#[test]
fn a_session_whose_wait_timed_out_still_takes_notices() {
    let world = World::without_signs();
    world.participant("planner");
    let timed = world
        .person()
        .run(&[&WAIT[..], &["--timeout", "1s"]].concat());
    assert_eq!(timed.failed(3), "");
    world.until_taking_notices("planner", true);
}

#[test]
fn it_waits_out_an_older_daemon_and_ends_at_a_newer_one() {
    let current = Build::current().protocol;
    let build = |protocol| Build {
        commit: "bbbbbbbbbbbb".into(),
        protocol,
        ..Build::current()
    };
    let mut world = World::without_daemon();
    world.start_build(Limits::default(), build(current - 1));
    let (adapter, proxy) = watched(&world);
    let listening = start(&adapter, eager());
    proxy.until_requests(3);
    world.stop();
    world.start(Limits::default());
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let notice = listening.join().unwrap().ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");

    let before = proxy.requests();
    let listening = start(&adapter, eager());
    proxy.until_requests(before + 1);
    world.stop();
    world.start_build(Limits::default(), build(current + 1));
    let failed = listening.join().unwrap().failed(6);
    assert!(failed.starts_with("version mismatch: "), "{failed}");
}

#[test]
fn it_waits_out_a_database_that_is_locked() {
    let world = World::with_limits(short());
    world.participant("planner");
    world.participant("fixer").send("planner", "Hello.");
    let other =
        rusqlite::Connection::open(world.daemon_directory().join("broker.sqlite3")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let (adapter, proxy) = watched(&world);
    let listening = start(&adapter, eager());
    proxy.until_requests(2);
    other.execute_batch("ROLLBACK").unwrap();
    let notice = listening.join().unwrap().ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");
}

/// Starts a `notices --wait` that prints into this.
fn printing_into(adapter: &Caller, stdout: impl Into<Stdio>) -> std::process::Child {
    let mut command = adapter.command(&WAIT);
    command
        .stdout(stdout)
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn it_ends_when_nobody_holds_the_other_end_of_its_output() {
    let world = World::without_signs();
    world.participant("planner");
    let (adapter, proxy) = watched(&world);
    let mut piped = printing_into(&adapter, Stdio::piped());
    proxy.until_listening(1);
    drop(piped.stdout.take());
    assert_eq!(piped.wait().unwrap().code(), Some(7));

    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut connected = printing_into(&adapter, OwnedFd::from(theirs));
    proxy.until_listening(2);
    drop(ours);
    assert_eq!(connected.wait().unwrap().code(), Some(7));

    // Also while there is no daemon to listen to.
    let nowhere = world
        .person()
        .through(&world.root().join("nowhere/broker.sock"));
    let mut piped = printing_into(&nowhere, Stdio::piped());
    drop(piped.stdout.take());
    assert_eq!(piped.wait().unwrap().code(), Some(7));

    // What came since was not counted as told.
    world.participant("fixer").send("planner", "Hello.");
    let notice = adapter.run(&PLAIN).ok();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");
}

#[test]
fn it_goes_on_while_its_output_can_still_be_read() {
    let world = World::without_signs();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);

    let path = world.root().join("output");
    let mut to_file = printing_into(&adapter, File::create(&path).unwrap());
    proxy.until_listening(1);
    fixer.send("planner", "One.");
    assert_eq!(to_file.wait().unwrap().code(), Some(0));
    let notice = std::fs::read_to_string(&path).unwrap();
    assert!(notice.contains("\nmail: c1.1 from fixer\n"), "{notice}");

    // A reader that only says that it writes nothing has not gone.
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    ours.shutdown(Shutdown::Write).unwrap();
    let mut connected = printing_into(&adapter, OwnedFd::from(theirs));
    proxy.until_listening(2);
    fixer.send("c1", "Two.");
    assert_eq!(connected.wait().unwrap().code(), Some(0));
    let mut notice = String::new();
    ours.read_to_string(&mut notice).unwrap();
    assert!(notice.contains("\nmail: c1.2 from fixer\n"), "{notice}");
}

#[test]
fn a_token_that_is_refused_ends_it_at_once_or_while_it_listens() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let wait = ["notices", "--session", "claude:one", "--wait"];
    let expired = world.token_holder(&issuer.expired(&principal()));
    let failed = expired.run(&wait).failed(5);
    assert!(failed.starts_with("token refused: "), "{failed}");

    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.restricted_socket(), 0);
    let operator = world.person();
    let key = issuer.key_id();
    let [retired, blocked, distrusted] = [principal(), principal(), principal()];
    let ways: [(&str, &[&str], &str); 3] = [
        (
            &retired,
            &["retire", "child", "--operator"],
            "participant retired: child ",
        ),
        (
            &blocked,
            &["block", "add", &blocked, "--operator"],
            "token refused: ",
        ),
        (
            &distrusted,
            &["trust", "remove", &key, "--operator"],
            "token refused: ",
        ),
    ];
    for (number, (principal, end, expected)) in ways.into_iter().enumerate() {
        // Of which only the first is bound to a Participant.
        let holder = operator
            .clone()
            .env("FORGE_IDENTITY", issuer.token(principal))
            .through(&socket);
        if number == 0 {
            holder.run(&["register", "--name", "child"]).ok();
        }
        let listening = holder.start(&wait);
        proxy.until_listening(number + 1);
        // While the Restricted Socket is on, the last Issuer cannot be removed.
        if number == 2 {
            world.trust(&TestIssuer::new());
        }
        operator.run(end).ok();
        let failed = listening.end().failed(5);
        assert!(failed.starts_with(expected), "{failed}");
        if number == 0 {
            let failed = holder.run(&wait).failed(5);
            assert!(failed.starts_with(expected), "{failed}");
        }
    }
}

#[test]
fn it_is_no_wait_and_does_not_count_as_being_seen() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    world
        .token_holder(&token)
        .run(&["register", "--name", "child"])
        .ok();
    world.participant("planner");
    let last = world.participant("last");
    let listed = || -> Vec<(String, String)> {
        let listed = world.person().run(&["participants"]).ok();
        let rows = listed.lines().skip(1).map(|line| {
            let cells: Vec<&str> = line.split_whitespace().collect();
            (cells[0].to_owned(), cells[cells.len() - 3].to_owned())
        });
        rows.collect()
    };
    // Seen last first.
    let expected = ["last", "planner", "child"].map(|name| (name.to_owned(), "no".to_owned()));
    assert_eq!(listed(), expected);
    let (adapter, proxy) = watched(&world);
    let host = adapter.start(&WAIT);
    let holder = adapter.env("FORGE_IDENTITY", &token);
    let child = holder.start(&["notices", "--session", "claude:one", "--wait"]);
    proxy.until_listening(2);
    let stop = ["notices", "--session", "claude:two", "--stop"];
    assert_eq!(holder.run(&stop).ok(), "");
    assert_eq!(listed(), expected);
    for (name, listening) in [("planner", host), ("child", child)] {
        let sent = last.run_input(&["send", name], "Hello.").ok();
        assert!(!sent.contains("is waiting for this"), "{sent}");
        listening.end().ok();
    }
    assert_eq!(listed(), expected);
}
