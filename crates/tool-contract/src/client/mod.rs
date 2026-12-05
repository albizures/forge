//! A blocking client for the contract's identity command, status query and restore command.
//!
//! It uses only `std`: no async runtime and no HTTP crate. Every call takes a timeout; a child
//! process that runs past it is killed and reaped.

mod http;
pub(crate) mod process;

pub use http::{NotAnswering, status};

use std::fmt;
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::wire::StableIdentity;
use crate::{CONTRACT_VERSION, Identity};

use process::{Finished, RunError};

/// Runs `<binary> contract identity` and parses what it prints.
///
/// # Errors
///
/// Returns an [`IdentityError`] if the binary cannot be started, runs past `timeout` (it is then
/// killed), exits nonzero, prints an identity of a contract version other than
/// [`CONTRACT_VERSION`], or prints something that is not an identity.
pub fn identity(binary: &Path, timeout: Duration) -> Result<Identity, IdentityError> {
    identity_output(binary, timeout).map(|output| output.identity)
}

/// As [`identity`], and also returns the exact text the binary printed, for a consumer that
/// compares outputs.
///
/// # Errors
///
/// As [`identity`].
pub fn identity_output(binary: &Path, timeout: Duration) -> Result<IdentityOutput, IdentityError> {
    let finished = process::run(binary, &["contract".as_ref(), "identity".as_ref()], timeout)?;
    if !finished.status.success() {
        return Err(IdentityError::Failed(finished.into()));
    }
    Ok(IdentityOutput {
        identity: parse_identity(&finished.stdout)?,
        stdout: String::from_utf8_lossy(&finished.stdout).into_owned(),
    })
}

/// What `contract identity` printed, and the identity parsed from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityOutput {
    /// The identity.
    pub identity: Identity,
    /// Everything the binary printed on stdout.
    pub stdout: String,
}

/// Parses an identity, refusing one of another contract version by the keys every version keeps
/// before reading the fields that version may have changed.
fn parse_identity(stdout: &[u8]) -> Result<Identity, IdentityError> {
    let json = |error| IdentityError::Json {
        error,
        stdout: String::from_utf8_lossy(stdout).into_owned(),
    };
    let stable: StableIdentity = serde_json::from_slice(stdout).map_err(json)?;
    if stable.contract != CONTRACT_VERSION {
        return Err(IdentityError::UnsupportedContract {
            found: stable.contract,
        });
    }
    serde_json::from_slice(stdout).map_err(json)
}

/// Runs `<binary> contract restore --dir <dir>` and reports how it ended.
///
/// A nonzero exit is not an error here: it is the answer, in [`Restored::exit`].
///
/// # Errors
///
/// Returns a [`RestoreError`] if the binary cannot be started or runs past `timeout` (it is then
/// killed).
pub fn restore(binary: &Path, dir: &Path, timeout: Duration) -> Result<Restored, RestoreError> {
    let args = [
        "contract".as_ref(),
        "restore".as_ref(),
        "--dir".as_ref(),
        dir.as_os_str(),
    ];
    let finished = process::run(binary, &args, timeout).map_err(|error| match error {
        RunError::Spawn(error) => RestoreError::Spawn(error),
        RunError::TimedOut(timeout) => RestoreError::TimedOut(timeout),
    })?;
    let line = String::from_utf8_lossy(&finished.stdout)
        .trim_end()
        .to_owned();
    Ok(Restored {
        exit: finished.into(),
        line,
    })
}

/// How a `contract restore` run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// How it exited: success means nothing needed restoring or a backup was put back.
    pub exit: Exit,
    /// The human line it printed on stdout, without its trailing newline.
    pub line: String,
}

/// Why [`restore`] could not run `contract restore` to its end.
#[derive(Debug)]
pub enum RestoreError {
    /// The binary could not be started, or its output could not be read.
    Spawn(io::Error),
    /// The binary ran past the timeout and was killed.
    TimedOut(Duration),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(f, "could not run `contract restore`: {error}"),
            Self::TimedOut(timeout) => {
                write!(
                    f,
                    "`contract restore` did not finish within {timeout:?} and was killed"
                )
            }
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(error) => Some(error),
            Self::TimedOut(_) => None,
        }
    }
}

/// Why [`identity`] gave no identity.
#[derive(Debug)]
pub enum IdentityError {
    /// The binary could not be started, or its output could not be read.
    Spawn(io::Error),
    /// The binary ran past the timeout and was killed.
    TimedOut(Duration),
    /// The binary exited unsuccessfully.
    Failed(Exit),
    /// The binary implements a contract version other than [`CONTRACT_VERSION`]. Only `name` and
    /// `contract` were read, as they are the same in every version.
    UnsupportedContract {
        /// The version in the identity's `contract`.
        found: u32,
    },
    /// The binary's stdout is not an identity.
    Json {
        /// The parse error.
        error: serde_json::Error,
        /// What the binary printed.
        stdout: String,
    },
}

/// How a child process ended, for error reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exit {
    /// The exit code, or `None` if a signal ended the process.
    pub code: Option<i32>,
    /// The tail of what the process wrote to stderr.
    pub stderr_tail: String,
}

impl Exit {
    /// Whether the process exited 0.
    #[must_use]
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

impl From<Finished> for Exit {
    fn from(finished: Finished) -> Self {
        Self {
            code: finished.status.code(),
            stderr_tail: finished.stderr_tail(),
        }
    }
}

impl From<RunError> for IdentityError {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Spawn(error) => Self::Spawn(error),
            RunError::TimedOut(timeout) => Self::TimedOut(timeout),
        }
    }
}

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(f, "exited with code {code}")?,
            None => f.write_str("was ended by a signal")?,
        }
        if !self.stderr_tail.is_empty() {
            write!(f, "; stderr ends: {}", self.stderr_tail)?;
        }
        Ok(())
    }
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(f, "could not run `contract identity`: {error}"),
            Self::TimedOut(timeout) => {
                write!(
                    f,
                    "`contract identity` gave no answer within {timeout:?} and was killed"
                )
            }
            Self::Failed(exit) => write!(f, "`contract identity` {exit}"),
            Self::UnsupportedContract { found } => write!(
                f,
                "`contract identity` names contract {found}, not {CONTRACT_VERSION}"
            ),
            Self::Json { error, stdout } => {
                write!(
                    f,
                    "`contract identity` printed no valid identity ({error}): {stdout:?}"
                )
            }
        }
    }
}

impl std::error::Error for IdentityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(error) => Some(error),
            Self::Json { error, .. } => Some(error),
            Self::TimedOut(_) | Self::Failed(_) | Self::UnsupportedContract { .. } => None,
        }
    }
}
