//! CLI and daemon must speak the same protocol: records' own revision, checked on the JSON-RPC
//! endpoint before anything else.
use crate::{
    contract::exchange,
    support::{World, build, short},
};
use forge_records_cli::Build;

fn named(commit: &str, protocol: u32) -> Build {
    Build {
        commit: commit.into(),
        protocol,
        ..build()
    }
}

#[test]
fn a_mismatch_is_version_mismatch_and_names_both_builds_and_the_older_one() {
    let cases = [
        (
            2,
            1,
            "this forge-records is aaaaaaa (protocol 2), the daemon bbbbbbb (protocol 1). \
             The daemon is older and must be replaced.",
        ),
        (
            1,
            2,
            "this forge-records is aaaaaaa (protocol 1), the daemon bbbbbbb (protocol 2). \
             The CLI is older and must be replaced.",
        ),
    ];
    for (ours, theirs, expected) in cases {
        let mut world = World::without_daemon();
        world.start_build(named("bbbbbbbbbbbb", theirs));
        // Each would be refused for another reason if anything were checked before the protocol.
        for args in [
            &["record", "show", "999"][..],
            &["project", "list"],
            &["daemon", "status"],
        ] {
            let ours = named("aaaaaaaaaaaa", ours);
            let ran = world.person().run_build(short(), ours.clone(), args);
            assert_eq!(ran.refused(6, "version-mismatch"), format!("{expected}\n"));
            let json = [args, &["--json"]].concat();
            let ran = world.person().run_build(short(), ours, &json);
            assert_eq!(ran.refused_json(6, "version-mismatch"), expected);
        }
        world.stop();
        world.start();
        world.person().run(&["project", "list"]).ok();
    }
}

#[test]
fn the_protocol_is_checked_before_the_path_and_the_body() {
    let world = World::new();
    for (head, headers) in [
        ("POST /rpc", "x-records-protocol: 999\r\n"),
        ("POST /nonsense", "x-records-protocol: 999\r\n"),
        ("POST /rpc", ""),
        ("POST /rpc", "x-records-protocol: one\r\n"),
    ] {
        let answer = exchange(&world.socket(), head, headers, "not json");
        assert!(answer.starts_with("HTTP/1.1 426 "), "{head}: {answer}");
        // Changed by "How do existing Records and skills move to default@1?" (issue 09): Record payloads
        // changed shape, so the protocol is 3.
        assert!(answer.contains("x-records-protocol: 3\r\n"), "{answer}");
    }
}
