//! `daemon run --dir <dir>`: open the store, then serve the status query until SIGTERM or SIGINT.

use std::fs::{self, DirBuilder, File, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use forge_tool_contract::{
    NEEDS_OPERATOR_EXIT_CODE, SOCKET_PATH_MAX_BYTES, STATUS_PATH, Status, ToolName,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::store::{OpenError, Store};
use crate::trailer::Build;
use crate::{NAME, identity};

/// Runs the daemon on `dir` until a stop signal, and returns its exit code.
pub fn run(dir: &Path, build: &Build) -> ExitCode {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    let _lock = match lock(dir) {
        Ok(lock) => lock,
        Err(why) => return fail(&why),
    };
    if let Some(code) = build.exit_code_on_start {
        eprintln!("forge-fixture: exiting with {code} on start, as this build is told to");
        return exit_code(code);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(&format!("cannot start the runtime: {error}")),
    };
    runtime.block_on(async {
        let mut stop = match Stop::new(build.ignore_sigterm) {
            Ok(stop) => stop,
            Err(error) => return fail(&format!("cannot handle stop signals: {error}")),
        };
        match Store::new(dir).open(build) {
            Ok(()) => {}
            Err(OpenError::NeedsOperator(why)) => {
                eprintln!("forge-fixture: {why}");
                return exit_code(NEEDS_OPERATOR_EXIT_CODE);
            }
            Err(OpenError::Io(error)) => return fail(&format!("cannot open the store: {error}")),
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(build.start_delay_ms)) => {}
            () = stop.signalled() => return ExitCode::SUCCESS,
        }
        let status = Status {
            identity: identity(build),
            started,
        };
        match serve(dir, &status, &mut stop).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => fail(&why),
        }
    })
    // The lock is released as `_lock` drops, after the socket is gone.
}

/// The process exit code for `code`, or 1 for one a process cannot exit with.
fn exit_code(code: i32) -> ExitCode {
    u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from)
}

fn fail(why: &str) -> ExitCode {
    eprintln!("forge-fixture: {why}");
    ExitCode::FAILURE
}

/// Makes `dir` at 0700 if it is missing, and takes its exclusive lock.
pub fn lock(dir: &Path) -> Result<File, String> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|error| format!("cannot make {}: {error}", dir.display()))?;
    let path = dir.join("lock");
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(format!(
            "{} is in use by another forge-fixture",
            dir.display()
        )),
        Err(TryLockError::Error(error)) => Err(format!("cannot lock {}: {error}", path.display())),
    }
}

/// SIGTERM and SIGINT, caught so that they stop the daemon cleanly.
struct Stop {
    term: Signal,
    int: Signal,
    ignore_sigterm: bool,
}

impl Stop {
    fn new(ignore_sigterm: bool) -> io::Result<Self> {
        Ok(Self {
            term: signal(SignalKind::terminate())?,
            int: signal(SignalKind::interrupt())?,
            ignore_sigterm,
        })
    }

    /// Returns once a stop signal arrives. A build that ignores SIGTERM stops only on SIGINT.
    async fn signalled(&mut self) {
        loop {
            tokio::select! {
                _ = self.term.recv() => if !self.ignore_sigterm { return },
                _ = self.int.recv() => return,
            }
        }
    }
}

/// Binds the socket, serves the status query until a stop signal, then removes the socket.
async fn serve(dir: &Path, status: &Status, stop: &mut Stop) -> Result<(), String> {
    let name = ToolName::new(NAME).expect("the fixture's Tool Name is valid");
    let path = dir.join(name.socket_file_name());
    let length = path.as_os_str().len();
    if length > SOCKET_PATH_MAX_BYTES {
        return Err(format!(
            "the socket path {} is {length} bytes, longer than {SOCKET_PATH_MAX_BYTES}",
            path.display()
        ));
    }
    match fs::remove_file(&path) {
        Ok(()) => eprintln!("forge-fixture: replaced a stale socket"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot remove the stale socket: {error}")),
    }
    let listener = UnixListener::bind(&path)
        .map_err(|error| format!("cannot bind {}: {error}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("cannot set the mode of {}: {error}", path.display()))?;
    let body = serde_json::to_vec(status).expect("a status answer serializes");
    eprintln!("forge-fixture: listening on {}", path.display());
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => { tokio::spawn(answer(stream, body.clone())); }
                Err(error) => eprintln!("forge-fixture: cannot accept a connection: {error}"),
            },
            () = stop.signalled() => break,
        }
    }
    drop(listener);
    fs::remove_file(&path).map_err(|error| format!("cannot remove the socket: {error}"))?;
    eprintln!("forge-fixture: stopped");
    Ok(())
}

/// Reads one request head and answers it: the status for `GET /contract/status`, else 404.
async fn answer(mut stream: UnixStream, body: Vec<u8>) {
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(read) => head.extend_from_slice(&chunk[..read]),
        }
    }
    let request_line = head.split(|byte| *byte == b'\r').next().unwrap_or_default();
    let wanted = format!("GET {STATUS_PATH} HTTP/1.1");
    let (code, content_type, body) = if request_line == wanted.as_bytes() {
        ("200 OK", "application/json", body)
    } else {
        ("404 Not Found", "text/plain", b"not found\n".to_vec())
    };
    let mut response = format!(
        "HTTP/1.1 {code}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(&body);
    // A client that went away needs no answer.
    let _ = stream.write_all(&response).await;
    let _ = stream.shutdown().await;
}
