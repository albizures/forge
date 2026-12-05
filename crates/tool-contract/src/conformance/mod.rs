//! The conformance helper: runs a Tool binary through every rule of the Tool Contract.
//!
//! A Tool proves it conforms with one test. The author says whether the Tool has a store: a Tool
//! with one gives the helper its [`Scenarios`], so the helper can check exit 8 and restore too.
//!
//! ```no_run
//! use std::path::Path;
//!
//! use forge_tool_contract::conformance::{Conformance, Scenarios, Store};
//!
//! struct FixtureStore;
//!
//! impl Scenarios for FixtureStore {
//!     fn newer_store(&self, dir: &Path) {
//!         // Write a store from a later build into `dir`.
//! #       let _ = dir;
//!     }
//!
//!     fn newer_store_with_backup(&self, dir: &Path) {
//!         // The same, plus a backup this build can open.
//! #       let _ = dir;
//!     }
//! }
//!
//! // In an integration test of the `fixture` Tool, the path of its built binary is
//! // `env!("CARGO_BIN_EXE_forge-fixture")`.
//! # let binary = "target/debug/forge-fixture";
//! Conformance::new(binary, Store::With(&FixtureStore))
//!     .run()
//!     .expect("forge-fixture follows the Tool Contract");
//! ```
//!
//! The helper makes its own temporary directories and stops every daemon it started, whether a
//! check passed or not. It stops at the first rule broken and reports it as a [`Failure`].

use std::fmt;
use std::path::{Path, PathBuf};

use crate::NEEDS_OPERATOR_EXIT_CODE;
use crate::client::Exit;

mod daemon;
mod identity;
mod lifecycle;
mod restore;
mod store;
mod tree;

/// One conformance run against one Tool binary.
#[derive(Debug)]
pub struct Conformance<'a> {
    binary: PathBuf,
    store: Store<'a>,
}

/// Whether the Tool has a store, which the author must say: with one, the store checks run on the
/// directories its [`Scenarios`] prepare; without one, `contract restore` must never change
/// anything.
#[derive(Clone, Copy)]
pub enum Store<'a> {
    /// The Tool keeps a store in its directory, prepared for each check by these scenarios.
    With(&'a dyn Scenarios),
    /// The Tool keeps no store: `contract restore` is always a no-op, and `daemon run` has no
    /// store to refuse.
    Without,
}

impl fmt::Debug for Store<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::With(_) => "With(..)",
            Self::Without => "Without",
        })
    }
}

/// The store states a Tool with a store sets up for the helper, each in a directory it is given.
///
/// The directory exists, is empty and has mode 0700. A method leaves it as `daemon run --dir` and
/// `contract restore --dir` would find it, and panics if it cannot.
pub trait Scenarios {
    /// Puts a store from a later build into `dir`, with no backup this build can open.
    fn newer_store(&self, dir: &Path);

    /// Puts a store from a later build into `dir`, with at least one backup this build can open.
    fn newer_store_with_backup(&self, dir: &Path);

    /// Puts a store whose migration fails into `dir`, and returns `true`. A Tool that cannot set
    /// one up keeps this default, which leaves `dir` alone and returns `false`, and the helper
    /// skips the check.
    fn failing_migration(&self, dir: &Path) -> bool {
        let _ = dir;
        false
    }
}

impl<'a> Conformance<'a> {
    /// Prepares a run against the Tool binary at `binary`, named `forge-<name>`, whose store is
    /// `store`.
    pub fn new(binary: impl Into<PathBuf>, store: Store<'a>) -> Self {
        Self {
            binary: binary.into(),
            store,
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
        restore::check_missing(&self.binary, scratch.path())?;
        let stopped = lifecycle::check(&self.binary, &name, &identity, scratch.path())?;
        // After the daemon checks, so a daemon that never answers fails as such first.
        restore::check_empty(&self.binary, &name, scratch.path())?;
        restore::check_no_op(&self.binary, &name, &stopped, Rule::RestoreAfterStopIsNoOp)?;
        match self.store {
            Store::With(scenarios) => store::check(&self.binary, &name, scenarios, scratch.path()),
            Store::Without => Ok(()),
        }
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
    /// `contract restore` on an empty directory exits 0, and the next `daemon run` there answers.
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
    /// `contract restore` on the directory of a stopped daemon exits 0, removes or renames no
    /// entry, and the next `daemon run` there answers.
    RestoreAfterStopIsNoOp,
    /// `daemon run` on a newer store exits 8 without answering and leaves no socket.
    NewerStoreNeedsOperator,
    /// `daemon run` on a store whose migration fails exits 8 without answering and leaves no
    /// socket.
    FailingMigrationNeedsOperator,
    /// `contract restore` on a newer store with an openable backup exits 0.
    RestoreNewerWithBackup,
    /// After `contract restore` puts a backup back, `daemon run` answers the status query.
    RestoredStoreAnswers,
    /// `contract restore` on a newer store with no openable backup exits nonzero, and not 8.
    RestoreNewerWithoutBackupFails,
    /// `contract restore` on a newer store with no openable backup leaves the directory
    /// byte-identical.
    RestoreNewerWithoutBackupChangesNothing,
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
                "`contract restore` on a missing directory exits 0 and leaves it missing"
            }
            Self::RestoreEmptyDirIsNoOp => {
                "`contract restore` on an empty directory exits 0, and the next `daemon run` answers"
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
                "the status answer's `started` lies between just before the start and the answer"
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
            Self::RestoreAfterStopIsNoOp => {
                "`contract restore` on a stopped daemon's directory exits 0, removes or renames \
                 nothing, and the next `daemon run` answers"
            }
            Self::NewerStoreNeedsOperator => {
                "`daemon run` on a newer store exits 8 and never creates a socket"
            }
            Self::FailingMigrationNeedsOperator => {
                "`daemon run` on a failing migration exits 8 and never creates a socket"
            }
            Self::RestoreNewerWithBackup => {
                "`contract restore` on a newer store with an openable backup exits 0"
            }
            Self::RestoredStoreAnswers => {
                "after `contract restore` puts a backup back, `daemon run` answers"
            }
            Self::RestoreNewerWithoutBackupFails => {
                "`contract restore` on a newer store without an openable backup exits nonzero, not 8"
            }
            Self::RestoreNewerWithoutBackupChangesNothing => {
                "`contract restore` on a newer store without an openable backup changes nothing"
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
    /// A directory changed when nothing in it should have. Paths are relative to the directory.
    Changed {
        /// Files and directories that appeared.
        added: Vec<PathBuf>,
        /// Files and directories that went away.
        removed: Vec<PathBuf>,
        /// Files whose contents, or entries whose kind, changed.
        modified: Vec<PathBuf>,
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
            Self::Changed {
                added,
                removed,
                modified,
            } => {
                let mut parts = Vec::new();
                for (what, paths) in [
                    ("added", added),
                    ("removed", removed),
                    ("changed", modified),
                ] {
                    if !paths.is_empty() {
                        let paths: Vec<_> = paths
                            .iter()
                            .map(|path| path.display().to_string())
                            .collect();
                        parts.push(format!("it {what} {}", paths.join(", ")));
                    }
                }
                f.write_str(&parts.join("; "))
            }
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

/// Whether `exit` is an ordinary failure: an exit code other than 0 and 8.
fn is_ordinary_failure(exit: &Exit) -> bool {
    exit.code
        .is_some_and(|code| code != 0 && code != NEEDS_OPERATOR_EXIT_CODE)
}
