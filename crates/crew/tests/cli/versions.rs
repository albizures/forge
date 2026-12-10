//! CLI and daemon must speak the same protocol.
use crate::support::{World, short};
use forge_crew::{Build, Limits};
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
fn a_mismatch_names_both_builds_and_the_older_one() {
    let cases = [
        (
            2,
            1,
            "this forge-crew is aaaaaaa (protocol 2), the daemon bbbbbbb (protocol 1). \
             The daemon is older and must be replaced.",
        ),
        (
            1,
            2,
            "this forge-crew is aaaaaaa (protocol 1), the daemon bbbbbbb (protocol 2). \
             The CLI is older and must be replaced.",
        ),
    ];
    for (ours, theirs, expected) in cases {
        let mut world = World::without_daemon();
        world.start_build(Limits::default(), build("bbbbbbbbbbbb", theirs));
        // Each would be answered, or change the key, if anything were done before the protocol.
        for args in [
            &["identity", "rotate", "--operator"][..],
            &["identity", "key"],
            &["daemon", "status"],
        ] {
            let ours = build("aaaaaaaaaaaa", ours);
            let ran = world.person().run_build(short(), ours.clone(), args);
            assert_eq!(ran.refused(6, "version-mismatch"), format!("{expected}\n"));
            let json = [args, &["--json"]].concat();
            let ran = world.person().run_build(short(), ours, &json);
            assert_eq!(ran.refused_json(6, "version-mismatch"), expected);
        }
        world.stop();
        world.start(Limits::default());
        world.person().run(&["identity", "key"]).ok();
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
        "POST /identity/rotate HTTP/1.1\r\nx-crew-protocol: 999\r\n",
        "POST /nonsense HTTP/1.1\r\nx-crew-protocol: 999\r\n",
        "POST /identity/rotate HTTP/1.1\r\n",
        "POST /identity/key HTTP/1.1\r\nx-crew-protocol: one\r\n",
    ] {
        let answer = answer(&format!(
            "{head}host: crew\r\nconnection: close\r\ncontent-length: 8\r\n\r\nnot json"
        ));
        assert!(answer.starts_with("HTTP/1.1 426 "), "{head}: {answer}");
        assert!(answer.contains("x-crew-protocol: 1\r\n"), "{answer}");
    }
}
