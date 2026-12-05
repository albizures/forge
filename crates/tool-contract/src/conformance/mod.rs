//! The conformance helper: runs a Tool binary through every rule of the Tool Contract.
//!
//! A Tool proves it conforms with one test:
//!
//! ```no_run
//! use forge_tool_contract::conformance::Conformance;
//!
//! // In an integration test of the `fixture` Tool, the path of its built binary is
//! // `env!("CARGO_BIN_EXE_forge-fixture")`.
//! # let binary = "target/debug/forge-fixture";
//! Conformance::new(binary)
//!     .run()
//!     .expect("forge-fixture follows the Tool Contract");
//! ```
//!
//! The helper makes its own temporary directories and stops every daemon it started, whether a
//! check passed or not. It stops at the first rule broken and reports it as a [`Failure`].

use std::fmt;
use std::path::{Path, PathBuf};

use crate::client::Exit;

mod daemon;
mod identity;
mod lifecycle;
mod restore;

/// One conformance run against one Tool binary.
#[derive(Debug)]
pub struct Conformance {
    binary: PathBuf,
}

impl Conformance {
    /// Prepares a run against the Tool binary at `binary`, named `forge-<name>`.
    pub fn new(binary: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
        }
    }

    /// Runs every check, and returns the first rule the binary breaks.
    ///
    /// # Errors
    ///
    /// Returns the [`Failure`] of the first check the binary fails.
    ///
    /// # Panics
    ///
    /// Panics if the helper cannot prepare its own temporary directories.
    pub fn run(&self) -> Result<(), Failure> {
        let (identity, name) = identity::check(&self.binary)?;
        let scratch = scratch();
        restore::check_no_op(&self.binary, scratch.path())?;
        lifecycle::check(&self.binary, &name, &identity, scratch.path())?;
        Ok(())
    }
}

/// A rule of the Tool Contract the binary broke, and what showed it.
#[derive(Clone, PartialEq, Eq)]
pub struct Failure {
    /// The rule broken.
    pub rule: Rule,
    /// What the helper found.
    pub evidence: Evidence,
}

impl Failure {
    fn new(rule: Rule, evidence: Evidence) -> Self {
        Self { rule, evidence }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.evidence)
    }
}

/// Shows the rule and evidence as text, so a test's `expect` reads as a report.
impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for Failure {}

/// A rule of the Tool Contract the helper checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Rule {
    /// `contract identity` exits 0 and prints an identity as JSON.
    IdentityIsJson,
    /// The identity's `name` is a Tool Name, and the binary is named `forge-<name>`.
    IdentityName,
    /// The identity's `contract` is the version this crate implements.
    IdentityContract,
    /// `contract identity` prints the same output on every run.
    IdentityIsStable,
    /// `contract restore` on a missing directory exits 0 and leaves it missing.
    RestoreMissingDirIsNoOp,
    /// `contract restore` on an empty directory exits 0 and leaves it empty.
    RestoreEmptyDirIsNoOp,
    /// `daemon run` on a missing directory starts and answers the status query.
    DaemonAnswers,
    /// `daemon run` creates its directory at mode 0700.
    DirectoryMode,
    /// `daemon run` creates `<name>.sock` at mode 0600.
    SocketMode,
    /// The status answer's `identity` equals what `contract identity` prints.
    StatusIdentity,
    /// The status answer's `started` lies between just before the start and the answer.
    StatusStarted,
    /// A second `daemon run` on the same directory fails with a code other than 0 or 8.
    SecondDaemonFails,
    /// `contract restore` fails while the daemon runs on its directory.
    RestoreFailsWhileDaemonRuns,
    /// On SIGTERM, `daemon run` exits 0 within the stop deadline.
    StopOnSigterm,
    /// On SIGTERM, `daemon run` removes its socket.
    StopRemovesSocket,
    /// On SIGTERM, `daemon run` releases its lock, so the next `daemon run` starts.
    StopReleasesLock,
    /// `daemon run` replaces a stale socket file left by a crash.
    StaleSocketReplaced,
    /// A socket path over the limit is an ordinary failure before bind, never truncated.
    LongSocketPathFails,
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::IdentityIsJson => "`contract identity` exits 0 and prints an identity as JSON",
            Self::IdentityName => {
                "the identity's `name` is a Tool Name and the binary is named `forge-<name>`"
            }
            Self::IdentityContract => "the identity's `contract` is the crate's contract version",
            Self::IdentityIsStable => "`contract identity` prints the same output on every run",
            Self::RestoreMissingDirIsNoOp => {
                "`contract restore` on a missing directory exits 0 and changes nothing"
            }
            Self::RestoreEmptyDirIsNoOp => {
                "`contract restore` on an empty directory exits 0 and changes nothing"
            }
            Self::DaemonAnswers => {
                "`daemon run` on a missing directory starts and answers the status query"
            }
            Self::DirectoryMode => "`daemon run` creates its directory at mode 0700",
            Self::SocketMode => "`daemon run` creates `<name>.sock` at mode 0600",
            Self::StatusIdentity => {
                "the status answer's `identity` equals what `contract identity` prints"
            }
            Self::StatusStarted => {
                "the status answer's `started` lies between just before the start and now"
            }
            Self::SecondDaemonFails => {
                "a second `daemon run` on the same directory fails with a code other than 0 or 8"
            }
            Self::RestoreFailsWhileDaemonRuns => "`contract restore` fails while the daemon runs",
            Self::StopOnSigterm => "on SIGTERM, `daemon run` exits 0 within 30 s",
            Self::StopRemovesSocket => "on SIGTERM, `daemon run` removes its socket",
            Self::StopReleasesLock => {
                "on SIGTERM, `daemon run` releases its lock, so a restart succeeds"
            }
            Self::StaleSocketReplaced => "`daemon run` replaces a stale socket file",
            Self::LongSocketPathFails => {
                "an over-long directory fails before bind with a code other than 0 or 8"
            }
        })
    }
}

/// What the helper found when a rule was broken.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Evidence {
    /// A command exited, or was ended by a signal, when it should not have.
    Exit(Exit),
    /// A value differs from the one the rule asks for.
    Mismatch {
        /// What the rule asks for.
        expected: String,
        /// What the helper found.
        found: String,
    },
    /// A file has the wrong permission bits.
    Mode {
        /// The file.
        path: PathBuf,
        /// The permission bits found.
        found: u32,
    },
    /// Another failure, as text: a client error, or a command that did not finish in time.
    Other(String),
}

impl fmt::Display for Evidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exit(exit) => write!(f, "it {exit}"),
            Self::Mismatch { expected, found } => {
                write!(f, "expected {expected:?}, found {found:?}")
            }
            Self::Mode { path, found } => write!(f, "{} has mode {found:04o}", path.display()),
            Self::Other(what) => f.write_str(what),
        }
    }
}

/// A fresh temporary directory, removed when dropped. Its path is kept short, so a socket inside
/// it stays within the contract's limit.
fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("fc")
        .tempdir()
        .expect("the helper creates a temporary directory")
}

/// The binary's file name, as text, for evidence.
fn file_name(binary: &Path) -> String {
    binary
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
