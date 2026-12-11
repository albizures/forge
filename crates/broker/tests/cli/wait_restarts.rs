//! A `wait` while daemons come and go.
use crate::support::{Caller, Ran, World, short};
use forge_broker::{Build, Limits};
use std::{
    io::{Read, Write},
    os::unix::net::UnixListener,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Far longer than a test may take.
const NEVER: Duration = Duration::from_secs(600);

fn world_where_planner_asked() -> (World, Caller, Caller) {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    (world, planner, reviewer)
}

/// Runs a wait with limits of its own.
fn start(caller: &Caller, limits: Limits, args: &'static [&'static str]) -> JoinHandle<Ran> {
    let caller = caller.clone();
    thread::spawn(move || caller.run_with(limits, args))
}

#[test]
fn a_pending_wait_does_not_delay_a_stop_and_goes_on_with_the_next_daemon() {
    let mut world = World::with_limits(Limits {
        drain: Duration::from_secs(120),
        ..Limits::default()
    });
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    let waits = [&["wait"][..], &["wait", "c1"], &["wait", "c1.1"]].map(|args| {
        let wait = planner.start(args);
        world.until_waiting("planner", true);
        wait
    });
    let stopping = Instant::now();
    world.stop();
    assert!(stopping.elapsed() < Duration::from_secs(60));
    world.start(Limits::default());
    // The new daemon knows of no wait but those that ask it.
    world.until_waiting("planner", true);
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    for wait in waits {
        assert_eq!(
            wait.end().ok(),
            "reply: c1.2 from reviewer answers c1.1 (ok)\nnext: forge-broker read c1\n"
        );
    }
}

#[test]
fn a_wait_survives_a_killed_daemon() {
    let mut world = World::without_daemon();
    let daemon = world.daemon_process();
    let planner = world.participant("planner");
    let wait = planner.start(&["wait"]);
    world.until_waiting("planner", true);
    daemon.kill();
    world.start(Limits::default());
    world.participant("reviewer").send("planner", "Hello.");
    assert!(wait.end().ok().starts_with("mail: c1.1 "));
}

#[test]
fn mail_that_came_while_no_daemon_answered_is_found() {
    let (mut world, planner, _) = world_where_planner_asked();
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    world.stop();
    // Through another socket, so that the wait sees neither this daemon nor the Reply at once.
    let directory = world.daemon_directory();
    let aside = world.root().join("aside");
    std::fs::rename(&directory, &aside).unwrap();
    let socket = aside.join("broker.sock");
    let daemon = forge_broker::Daemon::start(forge_broker::DaemonConfig {
        directory: aside.clone(),
        limits: Limits::default(),
        build: Build::current(),
    })
    .unwrap();
    world
        .claude("session-of-reviewer")
        .through(&socket)
        .run_input(&["reply", "c1.1"], "Done.")
        .ok();
    daemon.stop();
    std::fs::rename(&aside, &directory).unwrap();
    world.start(Limits::default());
    assert!(wait.end().ok().starts_with("reply: c1.2 "));
}

#[test]
fn the_deadline_stays_the_same() {
    let (mut world, planner, _) = world_where_planner_asked();
    let started = Instant::now();
    let wait = planner.start(&["wait", "c1.1", "--timeout", "4s"]);
    world.until_waiting("planner", true);
    thread::sleep(Duration::from_secs(2));
    world.stop();
    world.start(Limits::default());
    let again = Instant::now();
    let ran = wait.end();
    assert_eq!(ran.code, 3, "{ran:?}");
    assert!(
        ran.stdout.starts_with("timeout: nothing after 4s. "),
        "{ran:?}"
    );
    assert!(started.elapsed() >= Duration::from_secs(4));
    assert!(again.elapsed() < Duration::from_secs(4));
}

#[test]
fn it_is_the_same_participant_that_goes_on_waiting() {
    let (mut world, planner, _) = world_where_planner_asked();
    world.participant("fixer");
    let wait = planner.start(&["wait"]);
    world.until_waiting("planner", true);
    world.stop();
    let directory = world.daemon_directory();
    let aside = world.root().join("aside");
    std::fs::rename(&directory, &aside).unwrap();
    let daemon = forge_broker::Daemon::start(forge_broker::DaemonConfig {
        directory: aside.clone(),
        limits: Limits::default(),
        build: Build::current(),
    })
    .unwrap();
    let there = |caller: &Caller| caller.clone().through(&aside.join("broker.sock"));
    there(&planner)
        .run(&["register", "--continue", "fixer"])
        .ok();
    there(&world.claude("session-of-reviewer")).send("fixer", "Hello.");
    daemon.stop();
    std::fs::rename(&aside, &directory).unwrap();
    world.start(Limits::default());
    assert_eq!(
        wait.end().failed(5),
        "displaced: this Session now acts as fixer, and none as planner.\n"
    );
}

#[test]
fn no_answer_for_30_seconds_is_unavailable() {
    assert_eq!(Limits::default().silence, Duration::from_secs(30));
    let limits = Limits {
        silence: Duration::from_millis(300),
        ..short()
    };
    let expected = "broker unavailable: no answer on ~/broker/broker.sock for 300ms.\n\
                    next: tell your user. Do not start a daemon.\n";
    // From the beginning.
    let world = World::without_daemon();
    let started = Instant::now();
    let ran = world.claude("s1").run_with(limits, &["wait"]);
    assert!(started.elapsed() >= limits.silence);
    assert_eq!(ran.failed(6), expected);
    // With something there that only listens.
    std::fs::create_dir(world.daemon_directory()).unwrap();
    let _silent = UnixListener::bind(world.socket()).unwrap();
    assert_eq!(
        world.claude("s1").run_with(limits, &["wait"]).failed(6),
        expected
    );
    // After a daemon went.
    let (mut world, planner, _) = world_where_planner_asked();
    let wait = start(&planner, limits, &["wait", "c1.1", "--timeout", "24h"]);
    world.until_waiting("planner", true);
    world.stop();
    let stopped = Instant::now();
    assert_eq!(wait.join().unwrap().failed(6), expected);
    assert!(stopped.elapsed() < NEVER);
}

#[test]
fn the_30_seconds_begin_when_the_daemon_goes() {
    let limits = Limits {
        silence: Duration::from_secs(3),
        ..Limits::default()
    };
    let mut world = World::without_signs();
    let planner = world.participant("planner");
    let wait = start(&planner, limits, &["wait", "--timeout", "24h"]);
    world.until_waiting("planner", true);
    thread::sleep(Duration::from_millis(1500));
    let stopping = Instant::now();
    world.stop();
    wait.join().unwrap().failed(6);
    assert!(stopping.elapsed() >= limits.silence);
}

#[test]
fn an_answer_that_says_nothing_is_none() {
    let world = World::without_daemon();
    std::fs::create_dir(world.daemon_directory()).unwrap();
    let listener = UnixListener::bind(world.socket()).unwrap();
    let protocol = Build::current().protocol;
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            // Both fail only if the caller has gone.
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nx-broker-protocol: {protocol}\r\nconnection: close\r\n\r\n"
            );
        }
    });
    let limits = Limits {
        silence: Duration::from_millis(500),
        ..Limits::default()
    };
    assert_eq!(
        world
            .claude("s1")
            .run_with(limits, &["wait", "--timeout", "10s"])
            .failed(6),
        "broker unavailable: no answer on ~/broker/broker.sock for 500ms.\n\
         next: tell your user. Do not start a daemon.\n"
    );
}

#[test]
fn a_daemon_that_is_there_is_not_taken_for_silent() {
    let limits = Limits {
        silence: Duration::from_millis(500),
        ..Limits::default()
    };
    let world = World::with_limits(Limits {
        sign: Duration::from_millis(20),
        ..Limits::default()
    });
    let planner = world.participant("planner");
    let ran = planner.run_with(limits, &["wait", "--timeout", "2s"]);
    assert_eq!(ran.code, 3, "{ran:?}");
    assert!(Limits::default().sign * 2 < Limits::default().silence);
}

#[test]
fn a_daemon_that_falls_silent_is_unavailable() {
    let limits = Limits {
        silence: Duration::from_millis(500),
        ..Limits::default()
    };
    let world = World::without_signs();
    let planner = world.participant("planner");
    let failed = planner
        .run_with(limits, &["wait", "--timeout", "24h"])
        .failed(6);
    assert!(
        failed.starts_with("broker unavailable: no answer on "),
        "{failed}"
    );
}

#[test]
fn time_that_is_over_while_no_daemon_answers_is_unavailable_and_no_timeout() {
    let world = World::without_daemon();
    let started = Instant::now();
    let ran = world.claude("s1").run(&["wait", "--timeout", "1s"]);
    assert_eq!(
        ran.failed(6),
        "broker unavailable: no answer on ~/broker/broker.sock when the time to wait was over.\n\
         next: tell your user. Do not start a daemon.\n"
    );
    assert!(started.elapsed() >= Duration::from_secs(1));
}

#[test]
fn another_protocol_ends_it_at_once() {
    let mut world = World::new();
    let planner = world.participant("planner");
    let protocol = Build::current().protocol;
    let wait = planner.start(&["wait", "--timeout", "24h"]);
    world.until_waiting("planner", true);
    world.stop();
    world.start_build(
        Limits::default(),
        Build {
            commit: "bbbbbbbbbbbb".into(),
            protocol: protocol + 1,
            ..Build::current()
        },
    );
    let met = Instant::now();
    let failed = wait.end().failed(6);
    assert!(met.elapsed() < Limits::default().silence);
    assert!(
        failed.starts_with("version mismatch: this broker is ")
            && failed.ends_with(&format!(
                "(protocol {protocol}), the daemon bbbbbbb (protocol {}).\n\
                 next: run the command again.\n",
                protocol + 1
            )),
        "{failed}"
    );
}
