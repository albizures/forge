//! Stand-in Tool binaries for the client tests.

#![allow(dead_code)]

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Writes an executable shell script named `forge-<name>` with `body` into `dir`.
pub fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(format!("forge-{name}"));
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
    path
}

/// Retries `run` while the kernel reports the freshly written script busy: a parallel test's
/// fork can briefly hold its write descriptor open.
pub fn when_not_busy<T, E>(
    mut run: impl FnMut() -> Result<T, E>,
    busy: impl Fn(&E) -> bool,
) -> Result<T, E> {
    for _ in 0..50 {
        match run() {
            Err(error) if busy(&error) => std::thread::sleep(std::time::Duration::from_millis(20)),
            other => return other,
        }
    }
    run()
}

pub fn is_busy(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::ExecutableFileBusy
}

/// Asserts the process whose pid a stand-in wrote to `pid_file` no longer exists, not even as
/// an unreaped zombie.
pub fn assert_gone(pid_file: &Path) {
    let pid = fs::read_to_string(pid_file).expect("read pid file");
    let proc_dir = PathBuf::from(format!("/proc/{}", pid.trim()));
    assert!(!proc_dir.exists(), "process {} is still there", pid.trim());
}

/// A canned HTTP server on a Unix socket: it accepts one connection, reads the request head,
/// writes `response` and then holds the connection open until the test ends.
pub struct CannedServer {
    pub socket: PathBuf,
    request: std::sync::mpsc::Receiver<String>,
    _dir: tempfile::TempDir,
}

impl CannedServer {
    pub fn answering(response: impl Into<Vec<u8>>) -> Self {
        Self::serve(Some(response.into()), false)
    }

    /// Writes `response`, then closes the connection.
    pub fn answering_then_closing(response: impl Into<Vec<u8>>) -> Self {
        Self::serve(Some(response.into()), true)
    }

    /// Accepts the connection and reads the request, but never answers.
    pub fn silent() -> Self {
        Self::serve(None, false)
    }

    fn serve(response: Option<Vec<u8>>, close: bool) -> Self {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixListener;

        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("fixture.sock");
        let listener = UnixListener::bind(&socket).expect("bind");
        let (sender, request) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut head = Vec::new();
            let mut byte = [0; 1];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).expect("read") == 1 {
                head.push(byte[0]);
            }
            let _ = sender.send(String::from_utf8_lossy(&head).into_owned());
            if let Some(response) = response {
                stream.write_all(&response).expect("write");
            }
            if !close {
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
            drop(stream);
        });
        Self {
            socket,
            request,
            _dir: dir,
        }
    }

    /// The request head the client sent.
    pub fn request(&self) -> String {
        self.request
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the client sent a request")
    }
}

/// Waits until the freshly written stand-in at `binary` can be run, so the code under test never
/// meets a busy executable.
pub fn ready(binary: &Path) {
    when_not_busy(
        || std::process::Command::new(binary).arg("ready").output(),
        is_busy,
    )
    .expect("run stand-in");
}

/// Writes a stand-in Tool named `forge-<name>` into `dir`: a python3 daemon with no store that
/// follows the contract except for `flaws` (see `standin.py`). Each daemon it runs appends its
/// pid to `dir/pids`.
pub fn standin(dir: &Path, name: &str, flaws: &[&str]) -> PathBuf {
    standin_of_kind(dir, name, "no-store", flaws)
}

/// As [`standin`], with the stand-in's toy store (see `standin.py`).
pub fn standin_with_store(dir: &Path, name: &str, flaws: &[&str]) -> PathBuf {
    standin_of_kind(dir, name, "store", flaws)
}

fn standin_of_kind(dir: &Path, name: &str, kind: &str, flaws: &[&str]) -> PathBuf {
    let flaws = if flaws.is_empty() {
        "none".to_owned()
    } else {
        flaws.join(",")
    };
    let program = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/standin.py");
    let binary = script(
        dir,
        name,
        &format!(
            "STANDIN_PIDS='{}' exec python3 -I '{program}' {name} {kind} {flaws} \"$@\"",
            dir.join("pids").display()
        ),
    );
    ready(&binary);
    binary
}
