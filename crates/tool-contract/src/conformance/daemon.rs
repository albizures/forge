//! A `daemon run` the helper started: waited on until it answers, stopped with SIGTERM, and
//! killed when dropped, so no check leaves a daemon behind.

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};

use super::{Evidence, Failure, Rule};
use crate::client::{self, Exit, NotAnswering, process};
use crate::{STOP_DEADLINE, Status, ToolName};

/// How long a daemon may take to answer its first status query.
pub(super) const START_TIMEOUT: Duration = Duration::from_secs(30);

/// How long one status query may take.
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to sleep between checks on a starting or stopping daemon.
const POLL: Duration = Duration::from_millis(20);

/// How long to wait, after the daemon exits, for the rest of its stderr.
const STDERR_GRACE: Duration = Duration::from_secs(1);

/// The arguments of `daemon run --dir <dir>`.
pub(super) fn run_args(dir: &Path) -> [&OsStr; 4] {
    [
        "daemon".as_ref(),
        "run".as_ref(),
        "--dir".as_ref(),
        dir.as_os_str(),
    ]
}

/// A Tool binary and one directory its daemons run on, with the socket they bind there.
pub(super) struct ToolDir<'a> {
    binary: &'a Path,
    dir: &'a Path,
    socket: PathBuf,
}

impl<'a> ToolDir<'a> {
    /// The directory `dir` for the binary `binary` of the Tool `name`.
    pub(super) fn new(binary: &'a Path, name: &ToolName, dir: &'a Path) -> Self {
        Self {
            binary,
            dir,
            socket: dir.join(name.socket_file_name()),
        }
    }

    /// The path of the daemon's socket.
    pub(super) fn socket(&self) -> &Path {
        &self.socket
    }

    /// Runs `daemon run` on the directory and waits until it answers.
    pub(super) fn spawn(&self) -> Result<(Daemon, Status), NotStarted> {
        Daemon::start(self.binary, self.dir, self.socket.clone())
    }

    /// Starts the daemon, failing `rule` if it gives no status answer.
    pub(super) fn start(&self, rule: Rule) -> Result<(Daemon, Status), Failure> {
        self.spawn()
            .map_err(|why| Failure::new(rule, why.into_evidence()))
    }

    /// Stops the daemon with SIGTERM: it must exit 0 within the deadline and remove its socket.
    pub(super) fn stop(&self, mut daemon: Daemon) -> Result<(), Failure> {
        let Some(exit) = daemon.terminate(STOP_DEADLINE) else {
            return Err(Failure::new(
                Rule::StopOnSigterm,
                Evidence::Other(format!(
                    "`daemon run` was still running {STOP_DEADLINE:?} after SIGTERM and was killed"
                )),
            ));
        };
        if !exit.success() {
            return Err(Failure::new(Rule::StopOnSigterm, Evidence::Exit(exit)));
        }
        if fs::symlink_metadata(&self.socket).is_ok() {
            return Err(Failure::new(
                Rule::StopRemovesSocket,
                Evidence::Other(format!(
                    "{} still exists after the stop",
                    self.socket.display()
                )),
            ));
        }
        Ok(())
    }
}

pub(super) struct Daemon {
    child: Child,
    socket: PathBuf,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_closed: Receiver<()>,
}

/// Why a daemon gave no status answer.
pub(super) enum NotStarted {
    /// It could not be spawned.
    Spawn(std::io::Error),
    /// It exited first.
    Exited(Exit),
    /// It kept running without answering; it has been killed.
    Silent(NotAnswering),
}

impl NotStarted {
    pub(super) fn into_evidence(self) -> Evidence {
        match self {
            Self::Spawn(error) => Evidence::Other(format!("could not run `daemon run`: {error}")),
            Self::Exited(exit) => Evidence::Exit(exit),
            Self::Silent(reason) => Evidence::Other(format!(
                "`daemon run` kept running for {START_TIMEOUT:?} but was {reason}"
            )),
        }
    }
}

impl Daemon {
    /// Runs `<binary> daemon run --dir <dir>` and waits until it answers on `socket`.
    fn start(binary: &Path, dir: &Path, socket: PathBuf) -> Result<(Self, Status), NotStarted> {
        let mut child = Command::new(binary)
            .args(run_args(dir))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(NotStarted::Spawn)?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let (closed, stderr_closed) = mpsc::channel();
        if let Some(mut pipe) = child.stderr.take() {
            let stderr = Arc::clone(&stderr);
            thread::spawn(move || {
                let mut chunk = [0; 4096];
                while let Ok(read @ 1..) = pipe.read(&mut chunk) {
                    stderr
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .extend_from_slice(&chunk[..read]);
                }
                let _ = closed.send(());
            });
        }
        let mut daemon = Self {
            child,
            socket,
            stderr,
            stderr_closed,
        };
        let status = daemon.answering()?;
        Ok((daemon, status))
    }

    /// Waits until the daemon answers the status query, exits, or runs out of time.
    fn answering(&mut self) -> Result<Status, NotStarted> {
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Some(exit) = self.exited() {
                return Err(NotStarted::Exited(exit));
            }
            match client::status(&self.socket, QUERY_TIMEOUT) {
                Ok(status) => return Ok(status),
                Err(reason) if Instant::now() >= deadline => {
                    self.kill();
                    return Err(NotStarted::Silent(reason));
                }
                Err(_) => thread::sleep(POLL),
            }
        }
    }

    /// Sends SIGTERM and waits up to `deadline` for the exit. `None` means it is still running.
    pub(super) fn terminate(&mut self, deadline: Duration) -> Option<Exit> {
        if self.exited().is_none() {
            // It fails only for a process that has already ended, which the wait below shows.
            let _ = kill_process(Pid::from_child(&self.child), Signal::TERM);
        }
        let deadline = Instant::now() + deadline;
        loop {
            if let Some(exit) = self.exited() {
                return Some(exit);
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(POLL);
        }
    }

    /// How the daemon ended, if it has.
    fn exited(&mut self) -> Option<Exit> {
        let status = match self.child.try_wait() {
            Ok(Some(status)) => status,
            Ok(None) => return None,
            Err(error) => {
                return Some(Exit {
                    code: None,
                    stderr_tail: format!("could not wait for it: {error}"),
                });
            }
        };
        Some(self.exit(status))
    }

    fn exit(&self, status: ExitStatus) -> Exit {
        let _ = self.stderr_closed.recv_timeout(STDERR_GRACE);
        let stderr = self
            .stderr
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Exit {
            code: status.code(),
            stderr_tail: process::tail(&stderr),
        }
    }

    fn kill(&mut self) {
        // Both fail only for a process that has already ended and been reaped.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.kill();
    }
}
