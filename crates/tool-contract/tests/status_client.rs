mod support;

use std::time::{Duration, Instant};

use forge_tool_contract::client::{self, NotAnswering};
use forge_tool_contract::{Identity, Status};
use support::CannedServer;

const TIMEOUT: Duration = Duration::from_secs(10);

const BODY: &str = r#"{"identity":{"name":"fixture","version":"1.2.3","commit":"0123456789abcdef0123456789abcdef01234567","dirty":false,"contract":1},"started":1764892800123,"extra":true}"#;

fn expected() -> Status {
    Status {
        identity: Identity {
            name: "fixture".to_owned(),
            version: "1.2.3".to_owned(),
            commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            dirty: false,
            contract: 1,
        },
        started: 1_764_892_800_123,
    }
}

fn ok_with_length(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn a_200_with_a_good_body_parses_into_a_status() {
    let server = CannedServer::answering(ok_with_length(BODY));

    let status = client::status(&server.socket, TIMEOUT).expect("status");

    assert_eq!(status, expected());
}

#[test]
fn the_request_carries_only_the_host_header_http_1_1_requires() {
    let server = CannedServer::answering(ok_with_length(BODY));

    client::status(&server.socket, TIMEOUT).expect("status");

    assert_eq!(
        server.request(),
        "GET /contract/status HTTP/1.1\r\nHost: localhost\r\n\r\n"
    );
}

#[test]
fn a_chunked_200_parses_into_a_status() {
    let (first, second) = BODY.split_at(40);
    let server = CannedServer::answering(format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ntransfer-encoding: chunked\r\n\r\n\
         {:x}\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\n\r\n",
        first.len(),
        second.len()
    ));

    let status = client::status(&server.socket, TIMEOUT).expect("status");

    assert_eq!(status, expected());
}

#[test]
fn a_404_is_not_answering_with_its_status_code() {
    let server = CannedServer::answering("HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n");

    let error = client::status(&server.socket, TIMEOUT).expect_err("404");

    assert!(matches!(error, NotAnswering::Status(404)), "got {error:?}");
}

#[test]
fn a_body_that_is_not_a_status_is_not_answering_with_the_body() {
    let server = CannedServer::answering(ok_with_length(r#"{"started":1}"#));

    let error = client::status(&server.socket, TIMEOUT).expect_err("bad body");

    let NotAnswering::Body { body, .. } = error else {
        panic!("expected a body error, got {error:?}");
    };
    assert_eq!(body, r#"{"started":1}"#);
}

#[test]
fn an_answer_that_is_not_http_is_not_answering_as_malformed() {
    let server = CannedServer::answering("hello\r\n\r\n");

    let error = client::status(&server.socket, TIMEOUT).expect_err("not HTTP");

    assert!(matches!(error, NotAnswering::Malformed(_)), "got {error:?}");
}

#[test]
fn a_hang_past_the_timeout_is_not_answering_as_timed_out() {
    let server = CannedServer::silent();
    let started = Instant::now();

    let error = client::status(&server.socket, Duration::from_millis(300)).expect_err("hang");

    assert!(
        matches!(error, NotAnswering::TimedOut(timeout) if timeout == Duration::from_millis(300)),
        "got {error:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the client waited too long"
    );
}

#[test]
fn a_body_cut_short_by_a_hang_is_not_answering_as_timed_out() {
    let server = CannedServer::answering(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 500\r\n\r\n{",
    );

    let error = client::status(&server.socket, Duration::from_millis(300)).expect_err("hang");

    assert!(matches!(error, NotAnswering::TimedOut(_)), "got {error:?}");
}

#[test]
fn a_missing_socket_is_not_answering_as_no_socket() {
    let dir = tempfile::tempdir().expect("tempdir");

    let error = client::status(&dir.path().join("fixture.sock"), TIMEOUT).expect_err("no socket");

    assert!(matches!(error, NotAnswering::NoSocket), "got {error:?}");
}

#[test]
fn a_stale_socket_file_is_not_answering_as_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let socket = dir.path().join("fixture.sock");
    drop(std::os::unix::net::UnixListener::bind(&socket).expect("bind"));

    let error = client::status(&socket, TIMEOUT).expect_err("refused");

    assert!(matches!(error, NotAnswering::Refused), "got {error:?}");
}

#[test]
fn a_200_ended_by_closing_the_connection_parses_into_a_status() {
    let server = CannedServer::answering_then_closing(format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{BODY}"
    ));

    let status = client::status(&server.socket, TIMEOUT).expect("status");

    assert_eq!(status, expected());
}

#[test]
fn a_chunk_size_past_any_body_length_is_not_answering_as_malformed() {
    let server = CannedServer::answering(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ntransfer-encoding: chunked\r\n\r\n\
         1\r\n{\r\nffffffffffffffff\r\n",
    );

    let error = client::status(&server.socket, TIMEOUT).expect_err("huge chunk");

    assert!(matches!(error, NotAnswering::Malformed(_)), "got {error:?}");
}

#[test]
fn a_status_of_another_contract_version_is_refused_with_its_version() {
    // A future contract version may change every identity field but `name` and `contract`.
    let server = CannedServer::answering(ok_with_length(
        r#"{"identity":{"name":"fixture","version":3,"contract":2},"started":"soon"}"#,
    ));

    let error = client::status(&server.socket, TIMEOUT).expect_err("contract 2");

    assert!(
        matches!(error, NotAnswering::UnsupportedContract { found: 2 }),
        "got {error:?}"
    );
}
