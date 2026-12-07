//! The Tool Contract's command and status query, as forgeup uses them.
use crate::support::World;
use forge_tool_contract::{Identity, client};
use forge_workspaces::{Build, Limits};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_forge-workspaces"))
}

#[test]
fn the_identity_is_printed_without_an_environment_or_a_home() {
    let empty = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(binary())
            .args(args)
            .env_clear()
            .current_dir(empty.path())
            .output()
            .unwrap()
    };
    let (first, second) = (
        run(&["contract", "identity"]),
        run(&["contract", "identity"]),
    );
    assert!(first.status.success(), "{first:?}");
    assert_eq!(first, second);
    assert!(first.stderr.is_empty(), "{first:?}");
    let identity: Identity = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(
        identity,
        Identity {
            name: "workspaces".into(),
            version: "0.1.0".into(),
            commit: Build::current().commit,
            dirty: Build::current().dirty,
            contract: 1,
        }
    );
    assert!(
        String::from_utf8_lossy(&first.stdout).starts_with(r#"{"name":"workspaces","#),
        "{first:?}"
    );
    // `--json` changes nothing: it is JSON already.
    assert_eq!(run(&["contract", "identity", "--json"]), first);
    assert_eq!(std::fs::read_dir(empty.path()).unwrap().count(), 0);

    // What the contract crate's client accepts, as forgeup reads it.
    let read = client::identity_output(binary(), TIMEOUT).unwrap();
    assert_eq!(read.identity, identity);
    assert_eq!(read.stdout.as_bytes(), first.stdout);
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    u64::try_from(since.as_millis()).unwrap()
}

#[test]
fn the_status_query_answers_without_the_protocol_header() {
    let before = now();
    let mut world = World::without_daemon();
    let build = Build {
        commit: "bbbbbbbbbbbb".into(),
        ..Build::current()
    };
    world.start_build(Limits::default(), build.clone());
    let after = now();

    // The contract crate's client sends no forge-workspaces header.
    let status = client::status(&world.socket(), TIMEOUT).unwrap();
    assert_eq!(
        status.identity,
        Identity {
            name: "workspaces".into(),
            version: "0.1.0".into(),
            commit: "bbbbbbbbbbbb".into(),
            dirty: build.dirty,
            contract: 1,
        }
    );
    assert!((before..=after).contains(&status.started), "{status:?}");
    assert_eq!(client::status(&world.socket(), TIMEOUT).unwrap(), status);

    // Even when the database is gone, since it is never touched.
    std::fs::remove_file(world.daemon_directory().join("workspaces.sqlite3")).unwrap();
    assert_eq!(client::status(&world.socket(), TIMEOUT).unwrap(), status);
}

#[test]
fn every_other_request_without_the_protocol_header_is_refused() {
    let world = World::new();
    for head in [
        "GET /contract/nonsense",
        "GET /status",
        "POST /status",
        "POST /workspace/list",
        "POST /contract/status",
        "GET /contract/status/",
    ] {
        let mut stream = UnixStream::connect(world.socket()).unwrap();
        write!(
            stream,
            "{head} HTTP/1.1\r\nhost: workspaces\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{{}}"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 426 "), "{head}: {answer}");
        assert!(answer.contains("x-workspaces-protocol: 1\r\n"), "{answer}");
    }
}
