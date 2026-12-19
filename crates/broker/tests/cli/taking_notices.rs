//! Who takes Notices, as senders and `participants` see it.
use crate::support::{Caller, Proxy, TestIssuer, World, body, principal, record};
use forge_broker::Limits;
use std::{
    os::unix::net::UnixListener,
    process::Stdio,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const PLANNER: [&str; 3] = ["notices", "--session", "claude:session-of-planner"];

const LISTEN: [&str; 4] = [PLANNER[0], PLANNER[1], PLANNER[2], "--wait"];

const STOP: [&str; 4] = [PLANNER[0], PLANNER[1], PLANNER[2], "--stop"];

const TAKES_NONE: &str =
    "planner is not waiting and takes no Notices; it will see this only when it next checks.\n";

const LISTENS: &str = "planner is being given Notice of this now.\n";

/// Sends a Message, and returns what its sender is told of the Recipient.
#[track_caller]
fn told(sender: &Caller, target: &str) -> String {
    let sent = sender.run_input(&["send", target], "Hello.").ok();
    let line = sent
        .split_inclusive('\n')
        .find(|line| line.starts_with("planner "));
    line.unwrap_or_else(|| panic!("{sent}")).to_owned()
}

/// What `participants` shows under `WAITING` and `NOTICES`.
#[track_caller]
fn shown(world: &World, name: &str) -> [String; 2] {
    let listed = world.person().run(&["participants"]).ok();
    let row = listed
        .lines()
        .find(|line| line.split_whitespace().next() == Some(name));
    let cells: Vec<&str> = row.unwrap().split_whitespace().collect();
    [cells.len() - 3, cells.len() - 2].map(|column| cells[column].to_owned())
}

/// Asserts that this says of planner that it last checked for Notices just now.
#[track_caller]
fn assert_busy(told: &str) {
    let time = told
        .strip_prefix("planner is probably busy: it last checked for Notices at ")
        .and_then(|rest| {
            rest.strip_suffix(", and should be given Notice of this when it next does.\n")
        })
        .unwrap_or_else(|| panic!("{told}"));
    // With its date, if midnight passed meanwhile.
    let time = time.rsplit(' ').next().unwrap();
    assert!(time.len() == 5 && time.as_bytes()[2] == b':', "{told}");
}

#[test]
fn a_session_that_asked_for_notices_is_shown_as_taking_them_and_probably_busy() {
    let world = World::new();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    assert_eq!(shown(&world, "planner"), ["no", "no"]);
    assert_eq!(told(&fixer, "planner"), TAKES_NONE);

    let adapter = world.person();
    adapter.run(&PLANNER).ok();
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    assert_eq!(shown(&world, "fixer"), ["no", "no"]);
    assert_busy(&told(&fixer, "planner"));
    // One that finds nothing counts too, and so does a Reply's sender.
    adapter.run(&PLANNER).ok();
    assert_eq!(adapter.run(&PLANNER).failed(3), "");
    let request = planner.request("fixer", "Which branch?");
    fixer.run(&["read", "c3"]).ok();
    let replied = fixer.run_input(&["reply", &request], "main.").ok();
    let recipient = replied.split_inclusive('\n').nth(1).unwrap();
    assert_busy(recipient);
}

/// A way to the daemon that shows when a `notices --wait` is listening.
fn watched(world: &World) -> (Caller, Proxy) {
    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.socket(), 0);
    (world.person().through(&socket), proxy)
}

#[test]
fn a_listening_session_is_reported_as_given_notice_by_the_message_that_ends_it() {
    let world = World::without_signs();
    let planner = world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);
    let listening = adapter.start(&LISTEN);
    proxy.until_listening(1);
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    assert_eq!(told(&fixer, "planner"), LISTENS);
    listening.end().ok();
    // It does not listen any more.
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    assert_busy(&told(&fixer, "c1"));

    // A wait for the Message comes first, and one for something else does not.
    let request = planner.request("fixer", "Which branch?");
    planner.run(&["read", "c1"]).ok();
    for (target, waits) in [("c1", true), ("c2", false)] {
        let listening = adapter.start(&LISTEN);
        proxy.until_listening(if waits { 2 } else { 3 });
        let wait = planner.start(&["wait", target]);
        world.until_waiting("planner", true);
        assert_eq!(shown(&world, "planner"), ["yes", "yes"]);
        let expected = if waits {
            "planner is waiting for this.\n"
        } else {
            LISTENS
        };
        assert_eq!(told(&fixer, "c1"), expected);
        listening.end().ok();
        wait.kill();
        world.until_waiting("planner", false);
        planner.run(&["read", "c1"]).ok();
    }

    // A Reply says the same.
    fixer.run(&["read", "c2"]).ok();
    let listening = adapter.start(&LISTEN);
    proxy.until_listening(4);
    let replied = fixer.run_input(&["reply", &request], "main.").ok();
    assert!(
        replied.contains(&format!("final\n{LISTENS}next: ")),
        "{replied}"
    );
    listening.end().ok();
}

#[test]
fn a_session_counts_for_whom_it_acts_as_now_even_if_it_asked_before() {
    let world = World::without_signs();
    let fixer = world.participant("fixer");
    let adapter = world.person();
    let failed = adapter.run(&PLANNER).failed(5);
    assert!(failed.starts_with("not registered: "), "{failed}");
    let planner = world.participant("planner");
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    assert_busy(&told(&fixer, "planner"));

    let other = world.claude("other");
    other.run(&["register", "--name", "second"]).ok();
    other.run(&["register", "--continue", "planner"]).ok();
    assert_eq!(shown(&world, "planner"), ["no", "no"]);
    assert_eq!(told(&fixer, "c1"), TAKES_NONE);
    planner.run(&["register", "--continue", "second"]).ok();
    assert_eq!(shown(&world, "second"), ["no", "yes"]);
}

#[test]
fn giving_way_to_a_newer_call_changes_nothing() {
    let world = World::without_signs();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);
    let first = adapter.start(&LISTEN);
    proxy.until_listening(1);
    let second = adapter.start(&LISTEN);
    assert_eq!(first.end().failed(4), "");
    proxy.until_listening(2);
    assert_eq!(told(&fixer, "planner"), LISTENS);
    second.end().ok();

    let third = adapter.start(&LISTEN);
    proxy.until_listening(3);
    assert_eq!(adapter.run(&PLANNER).failed(3), "");
    assert_eq!(third.end().failed(4), "");
    assert_busy(&told(&fixer, "c1"));
}

#[test]
fn a_call_that_is_cut_off_makes_the_broker_forget_its_session() {
    let world = World::without_signs();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);
    // Each time the Session was remembered from before.
    let remember = || {
        assert_eq!(world.person().run(&PLANNER).failed(3), "");
        assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    };
    remember();
    let listening = adapter.start(&LISTEN);
    proxy.until_listening(1);
    listening.kill();
    world.until_taking_notices("planner", false);

    // Its reader goes, and it with it.
    remember();
    let mut command = adapter.command(&LISTEN);
    let mut listening = command.stdout(Stdio::piped()).spawn().unwrap();
    proxy.until_listening(2);
    drop(listening.stdout.take());
    assert_eq!(listening.wait().unwrap().code(), Some(7));
    world.until_taking_notices("planner", false);

    // One that does not listen, held up by a locked database.
    remember();
    let listening = adapter.start(&LISTEN);
    proxy.until_listening(3);
    let database = world.daemon_directory().join("broker.sqlite3");
    let other = rusqlite::Connection::open(database).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let asking = world.person().start(&PLANNER);
    // Says that the other has reached the daemon.
    assert_eq!(listening.end().failed(4), "");
    asking.kill();
    // Answers without the database, and after the daemon had time to notice.
    world.person().run(&["daemon", "status"]).ok();
    other.execute_batch("ROLLBACK").unwrap();
    world.until_taking_notices("planner", false);
    assert_eq!(told(&fixer, "planner"), TAKES_NONE);
}

#[test]
fn stopping_makes_the_broker_forget_a_session_until_its_next_call() {
    let world = World::without_signs();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let (adapter, proxy) = watched(&world);
    let listening = adapter.start(&LISTEN);
    proxy.until_listening(1);
    adapter.run(&STOP).ok();
    assert_eq!(shown(&world, "planner"), ["no", "no"]);
    assert_eq!(listening.end().failed(4), "");
    assert_eq!(shown(&world, "planner"), ["no", "no"]);
    assert_eq!(adapter.run(&PLANNER).failed(3), "");
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    adapter.run(&STOP).ok();
    assert_eq!(told(&fixer, "planner"), TAKES_NONE);
}

#[test]
fn a_restarted_daemon_remembers_nobody_until_the_next_call() {
    let mut world = World::new();
    world.participant("planner");
    let fixer = world.participant("fixer");
    let adapter = world.person();
    adapter.run(&PLANNER).failed(3);
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    world.stop();
    world.start(Limits::default());
    assert_eq!(shown(&world, "planner"), ["no", "no"]);
    assert_eq!(told(&fixer, "planner"), TAKES_NONE);
    adapter.run(&PLANNER).ok();
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
}

/// Sends a Message to planner, and returns when its sender is told that planner last checked, in
/// milliseconds.
fn last_checked(world: &World, sender: &Caller, recorder: &UnixListener) -> u128 {
    let address = recorder.local_addr().unwrap();
    let sender = sender.clone().through(address.as_pathname().unwrap());
    let sending = thread::spawn(move || told(&sender, "planner"));
    let (_, answer) = record(recorder, &world.socket());
    assert_busy(&sending.join().unwrap());
    let (_, time) = body(&answer).split_once("\"last_checked\":").unwrap();
    let digits = time.split(|other: char| !other.is_ascii_digit());
    digits.into_iter().next().unwrap().parse().unwrap()
}

#[test]
fn of_several_sessions_on_one_token_one_that_listens_or_else_the_latest_counts() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let fixer = world.participant("fixer");
    let [token, others] = ["planner", "other"].map(|name| {
        let token = issuer.token(&principal());
        let holder = world.token_holder(&token);
        holder.run(&["register", "--name", name]).ok();
        token
    });
    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.restricted_socket(), 0);
    let adapter = |token: &str| world.person().env("FORGE_IDENTITY", token).through(&socket);
    // The same Session beside another token, or none, is not planner's.
    let sessions: Vec<String> = (1..=6).map(|number| format!("claude:s{number}")).collect();
    let ask = |session: &str| ["notices", "--session", session].map(str::to_owned);
    let run = |caller: &Caller, session: &str, flag: Option<&str>| {
        let args = ask(session);
        let args: Vec<&str> = args.iter().map(String::as_str).chain(flag).collect();
        caller.run(&args)
    };
    assert_eq!(run(&adapter(&others), &sessions[0], None).failed(3), "");
    run(&world.person(), &sessions[0], None).failed(5);
    assert_eq!(shown(&world, "other"), ["no", "yes"]);
    assert_eq!(shown(&world, "planner"), ["no", "no"]);
    assert_eq!(told(&fixer, "planner"), TAKES_NONE);

    let planner = adapter(&token);
    for session in &sessions {
        run(&planner, session, None).ok();
    }
    let before = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    run(&planner, &sessions[2], None).failed(3);
    let recorder = UnixListener::bind(world.side_socket("recorder")).unwrap();
    let last = last_checked(&world, &fixer, &recorder);
    assert!(last >= before.as_millis(), "{last} {before:?}");
    // Once that one has stopped, the others still count.
    run(&planner, &sessions[2], Some("--stop")).ok();
    let last = last_checked(&world, &fixer, &recorder);
    assert!(last <= before.as_millis(), "{last} {before:?}");

    run(&planner, &sessions[4], None).ok();
    let listening = planner.start(&["notices", "--session", &sessions[4], "--wait"]);
    proxy.until_listening(1);
    assert_eq!(shown(&world, "planner"), ["no", "yes"]);
    assert_eq!(told(&fixer, "planner"), LISTENS);
    listening.end().ok();
    assert_busy(&told(&fixer, "planner"));
}
