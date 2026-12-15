//! CLI and daemon must speak the same protocol.
use crate::support::{World, short};
use forge_workspaces::{Build, Limits};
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
    // Protocol 3 added the Root Link commands, which a daemon of protocol 2 doesn't serve.
    assert_eq!(Build::current().protocol, 3);
    let cases = [
        (
            3,
            2,
            "this forge-workspaces is aaaaaaa (protocol 3), the daemon bbbbbbb (protocol 2). \
             The daemon is older and must be replaced.",
        ),
        (
            2,
            3,
            "this forge-workspaces is aaaaaaa (protocol 2), the daemon bbbbbbb (protocol 3). \
             The CLI is older and must be replaced.",
        ),
    ];
    for (ours, theirs, expected) in cases {
        let mut world = World::without_daemon();
        world.start_build(Limits::default(), build("bbbbbbbbbbbb", theirs));
        let root = world.new_root("factory");
        // Each would be refused for another reason if anything were checked before the protocol.
        for args in [
            &["workspace", "add", "bad.id"][..],
            &["workspace", "list"],
            &["daemon", "status"],
            &["root-link", "create", "--workspace", "bad.id"],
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
        let added = world
            .person()
            .run(&["workspace", "add", "factory", root.to_str().unwrap()]);
        added.ok();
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
        "POST /workspace/add HTTP/1.1\r\nx-workspaces-protocol: 999\r\n",
        "POST /nonsense HTTP/1.1\r\nx-workspaces-protocol: 999\r\n",
        "POST /workspace/add HTTP/1.1\r\nx-workspaces-protocol: 2\r\n",
        "POST /root-link/create HTTP/1.1\r\nx-workspaces-protocol: 2\r\n",
        "POST /workspace/add HTTP/1.1\r\n",
        "POST /workspace/list HTTP/1.1\r\nx-workspaces-protocol: one\r\n",
    ] {
        let answer = answer(&format!(
            "{head}host: workspaces\r\nconnection: close\r\ncontent-length: 8\r\n\r\nnot json"
        ));
        assert!(answer.starts_with("HTTP/1.1 426 "), "{head}: {answer}");
        assert!(answer.contains("x-workspaces-protocol: 3\r\n"), "{answer}");
    }
}
