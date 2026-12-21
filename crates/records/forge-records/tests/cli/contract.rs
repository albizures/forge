//! The Tool Contract's command and status query, as forgeup uses them.
use crate::support::{World, build};
use forge_records_cli::Build;
use forge_tool_contract::{Identity, client};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_forge-records"))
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
    assert_eq!(identity.name, "records");
    assert_eq!(identity.version, "0.1.0");
    assert_eq!(identity.contract, 1);
    assert_eq!(identity.commit.len(), 40, "{identity:?}");
    assert!(
        String::from_utf8_lossy(&first.stdout).starts_with(r#"{"name":"records","#),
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
        ..build()
    };
    world.start_build(build.clone());
    let after = now();

    // The contract crate's client sends no forge-records header.
    let status = client::status(&world.socket(), TIMEOUT).unwrap();
    assert_eq!(
        status.identity,
        Identity {
            name: "records".into(),
            version: "0.1.0".into(),
            commit: "bbbbbbbbbbbb".into(),
            dirty: build.dirty,
            contract: 1,
        }
    );
    assert!((before..=after).contains(&status.started), "{status:?}");
    assert_eq!(client::status(&world.socket(), TIMEOUT).unwrap(), status);

    // Even when the database is gone, since it is never touched.
    std::fs::remove_file(world.database()).unwrap();
    assert_eq!(client::status(&world.socket(), TIMEOUT).unwrap(), status);
}

/// Sends one raw HTTP request on the socket and returns the raw answer.
pub fn exchange(socket: &Path, head: &str, headers: &str, body: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    write!(
        stream,
        "{head} HTTP/1.1\r\nhost: records\r\nconnection: close\r\n{headers}content-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn every_other_request_without_the_protocol_header_is_refused() {
    let world = World::new();
    let call = r#"{"jsonrpc":"2.0","id":1,"method":"project_list"}"#;
    for head in [
        "GET /contract/nonsense",
        "GET /status",
        "POST /rpc",
        "POST /contract/status",
        "GET /contract/status/",
    ] {
        let answer = exchange(&world.socket(), head, "", call);
        assert!(answer.starts_with("HTTP/1.1 426 "), "{head}: {answer}");
        // Changed by "How do existing Records and skills move to default@1?" (issue 09): Record payloads
        // changed shape, so the protocol is 3.
        assert!(answer.contains("x-records-protocol: 3\r\n"), "{answer}");
    }
    // With the header, the same call is answered.
    let answer = exchange(
        &world.socket(),
        "POST /rpc",
        "x-records-protocol: 3\r\n",
        call,
    );
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    assert!(
        answer.ends_with(r#"{"jsonrpc":"2.0","id":1,"result":{"projects":[]}}"#),
        "{answer}"
    );
}
