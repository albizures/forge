//! One request and its answer as they pass between CLI and daemon.

use super::World;
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
};

/// Passes one request to the daemon and its answer back, and returns both.
pub fn record(listener: &UnixListener, daemon: &Path) -> (String, String) {
    let (mut client, _) = listener.accept().unwrap();
    let request = read_request(&mut client);
    let answer = post(daemon, &request);
    client.write_all(answer.as_bytes()).unwrap();
    (request, answer)
}

/// Asserts that a request that was done is refused with this changed.
#[track_caller]
pub fn refused_as_other_content(world: &World, request: &str, from: &str, to: &str) {
    // Of the same length, so that the header stays right.
    assert_eq!(from.len(), to.len());
    let changed = request.replace(from, to);
    assert_ne!(changed, request);
    let refused = post(&world.socket(), &changed);
    assert!(refused.starts_with("HTTP/1.1 422 "), "{to}: {refused}");
    assert!(
        refused.contains("already stored with other content"),
        "{to}: {refused}"
    );
}

/// What comes after the headers.
pub fn body(message: &str) -> &str {
    message.split_once("\r\n\r\n").unwrap().1
}

fn read_request(stream: &mut UnixStream) -> String {
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "the request is cut off");
        request.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8(request.clone()).unwrap();
        let length = text
            .split_once("\r\n\r\n")
            .map(|(head, body)| (head.to_lowercase(), body.len()));
        if let Some((head, length)) = length
            && head.contains(&format!("content-length: {length}"))
        {
            return text.replacen("\r\n", "\r\nconnection: close\r\n", 1);
        }
    }
}

/// Sends a request as it was recorded.
pub fn post(socket: &Path, request: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}
