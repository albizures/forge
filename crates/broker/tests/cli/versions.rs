//! CLI and daemon must speak the same protocol.
use crate::support::{World, short};
use forge_broker::{Build, Limits};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};

fn build(commit: &str, protocol: u32) -> Build {
    Build {
        commit: commit.into(),
        protocol,
        ..Build::current()
    }
}

#[test]
fn a_mismatch_names_both_builds_and_who_must_act() {
    let cases = [
        (
            3,
            2,
            "version mismatch: this broker is aaaaaaa (protocol 3), the daemon bbbbbbb (protocol 2).\n\
             next: tell your user to restart the daemon.\n",
        ),
        (
            2,
            3,
            "version mismatch: this broker is aaaaaaa (protocol 2), the daemon bbbbbbb (protocol 3).\n\
             next: run the command again.\n",
        ),
    ];
    for (ours, theirs, expected) in cases {
        let mut world = World::without_daemon();
        world.start_build(Limits::default(), build("bbbbbbbbbbbb", theirs));
        // Each would be refused for another reason if anything were checked before the protocol.
        for args in [
            &["register", "--name", "planner"][..],
            &["register", "--name", "c4"],
            &["participants", "nobody"],
        ] {
            let ran = world
                .claude("s1")
                .run_build(short(), build("aaaaaaaaaaaa", ours), args);
            assert_eq!(ran.failed(6), expected, "{args:?}");
        }
        world.stop();
        world.start(Limits::default());
        assert_eq!(
            world.person().run(&["participants"]).ok(),
            "no Participants are registered\n"
        );
    }
}

#[test]
fn the_protocol_is_checked_before_the_path_and_the_body() {
    let world = World::new();
    let answer = |request: &str| {
        let mut stream = UnixStream::connect(world.socket()).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    };
    for head in [
        "POST /register HTTP/1.1\r\nx-broker-protocol: 999\r\n",
        "POST /nonsense HTTP/1.1\r\nx-broker-protocol: 999\r\n",
        "POST /register HTTP/1.1\r\n",
        "GET /participants HTTP/1.1\r\nx-broker-protocol: one\r\n",
    ] {
        let answer = answer(&format!(
            "{head}host: broker\r\nconnection: close\r\ncontent-length: 8\r\n\r\nnot json"
        ));
        assert!(answer.starts_with("HTTP/1.1 426 "), "{head}: {answer}");
        assert!(answer.contains("x-broker-protocol: 4\r\n"), "{answer}");
    }
}

/// Release 2 took Spawn, its routes and its answers' fields away, so a CLI of release 1 must not
/// talk to this daemon, nor the other way round.
#[test]
fn a_client_of_the_release_before_spawn_left_is_refused() {
    let world = World::new();
    let current = Build::current();
    assert_eq!(current.protocol, 4);
    let ran = world.claude("s1").run_build(
        short(),
        build("aaaaaaaaaaaa", 3),
        &["register", "--name", "planner"],
    );
    let refused = ran.failed(6);
    assert!(
        refused.starts_with("version mismatch: this broker is aaaaaaa (protocol 3), the daemon ")
            && refused.contains(" (protocol 4).\nnext: run the command again.\n"),
        "{refused}"
    );
}
