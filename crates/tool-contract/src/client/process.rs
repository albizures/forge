//! Running a child process to completion within a timeout.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

/// How long to sleep between checks on a running child.
const POLL: Duration = Duration::from_millis(10);

/// The most stderr kept for error reports, in bytes.
const STDERR_TAIL_BYTES: usize = 2048;

/// A child that exited by itself within the timeout.
#[derive(Debug)]
pub(crate) struct Finished {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

impl Finished {
    /// The last [`STDERR_TAIL_BYTES`] of stderr, trimmed, as text.
    pub(crate) fn stderr_tail(&self) -> String {
        tail(&self.stderr)
    }
}

/// The last [`STDERR_TAIL_BYTES`] of `stderr`, trimmed, as text.
pub(crate) fn tail(stderr: &[u8]) -> String {
    let start = stderr.len().saturating_sub(STDERR_TAIL_BYTES);
    String::from_utf8_lossy(&stderr[start..]).trim().to_owned()
}

#[derive(Debug)]
pub(crate) enum RunError {
    Spawn(io::Error),
    TimedOut(Duration),
}

/// Runs `program` with `args`, stdin closed, and collects its output.
///
/// If the child or its output is not finished within `timeout`, the child is killed and reaped.
/// Output still held open by a grandchild is not waited for past the deadline.
pub(crate) fn run(
    program: &Path,
    args: &[&OsStr],
    timeout: Duration,
) -> Result<Finished, RunError> {
    let deadline = Instant::now() + timeout;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RunError::Spawn)?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());

    let Some(status) = wait_until(&mut child, deadline).map_err(|error| reap(&mut child, error))?
    else {
        kill(&mut child);
        return Err(RunError::TimedOut(timeout));
    };
    let stdout = collect(&stdout, deadline).ok_or(RunError::TimedOut(timeout))?;
    let stderr = collect(&stderr, deadline).ok_or(RunError::TimedOut(timeout))?;
    Ok(Finished {
        status,
        stdout: stdout.map_err(RunError::Spawn)?,
        stderr: stderr.map_err(RunError::Spawn)?,
    })
}

/// Reads `pipe` to its end on a thread of its own, so a full pipe never stalls the child.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = pipe.read_to_end(&mut bytes).map(|_| bytes);
            // The receiver is gone only if the caller gave up at its deadline.
            let _ = sender.send(read);
        });
    } else {
        let _ = sender.send(Ok(Vec::new()));
    }
    receiver
}

/// Waits for what [`drain`] read, until `deadline`. `None` means the deadline passed.
fn collect(
    receiver: &Receiver<io::Result<Vec<u8>>>,
    deadline: Instant,
) -> Option<io::Result<Vec<u8>>> {
    let left = deadline.saturating_duration_since(Instant::now());
    receiver.recv_timeout(left).ok()
}

/// Waits for `child` to exit until `deadline`. `None` means it is still running.
fn wait_until(child: &mut Child, deadline: Instant) -> io::Result<Option<ExitStatus>> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        thread::sleep(POLL.min(deadline - now));
    }
}

/// Kills and reaps `child`. Either step fails only if the child is already gone.
fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn reap(child: &mut Child, error: io::Error) -> RunError {
    kill(child);
    RunError::Spawn(error)
}
