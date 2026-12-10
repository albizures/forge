//! A socket between the CLI and the daemon that loses what a test chooses, as a daemon that stops
//! or a connection that breaks would.

use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// What the proxy loses.
#[derive(Clone, Copy)]
pub enum Loses {
    /// The answer to the first request to this path: the daemon did it, the CLI never hears.
    FirstAnswerTo(&'static str),
    /// Every request to this path: the daemon never has it.
    Every(&'static str),
}

/// Listens on `crew.sock` in a directory of its own, and passes each request to the daemon's
/// socket. A CLI whose `FORGE_CREW_DIR` is that directory talks to the daemon through it.
pub struct Proxy {
    directory: PathBuf,
}

impl Proxy {
    pub fn new(directory: PathBuf, daemon: PathBuf, loses: Loses) -> Self {
        std::fs::create_dir_all(&directory).unwrap();
        let listener = UnixListener::bind(directory.join("crew.sock")).unwrap();
        let lost = Arc::new(AtomicBool::new(false));
        // Lives as long as the test process; the socket goes with the temporary directory.
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(client) = client else { return };
                let (daemon, lost) = (daemon.clone(), Arc::clone(&lost));
                std::thread::spawn(move || pass(client, &daemon, loses, &lost));
            }
        });
        Self { directory }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }
}

fn pass(client: UnixStream, daemon: &Path, loses: Loses, lost: &AtomicBool) {
    let mut client = BufReader::new(client);
    let Some((path, request)) = message(&mut client) else {
        return;
    };
    if matches!(loses, Loses::Every(every) if every == path) {
        return;
    }
    let mut upstream = BufReader::new(UnixStream::connect(daemon).unwrap());
    upstream.get_mut().write_all(&request).unwrap();
    let Some((_, answer)) = message(&mut upstream) else {
        return;
    };
    if matches!(loses, Loses::FirstAnswerTo(first) if first == path)
        && !lost.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let _ = client.get_mut().write_all(&answer);
}

/// One HTTP/1.1 message with a `content-length`, and the second word of its first line.
fn message(stream: &mut BufReader<UnixStream>) -> Option<(String, Vec<u8>)> {
    let mut bytes = Vec::new();
    let mut length = 0;
    let mut first = String::new();
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).ok()? == 0 {
            return None;
        }
        bytes.extend_from_slice(line.as_bytes());
        if first.is_empty() {
            first.clone_from(&line);
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok()?;
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).ok()?;
    bytes.extend_from_slice(&body);
    let path = first.split_whitespace().nth(1)?.to_owned();
    Some((path, bytes))
}
