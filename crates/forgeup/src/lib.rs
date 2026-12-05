//! forgeup, the optional Forge Tool Manager.
//!
//! [`run`] is the one command entry point. It takes everything a command may
//! depend on explicitly, so nothing below it reads the process environment.

use clap::Parser;
use std::{ffi::OsString, io::Write, path::PathBuf, time::Duration};

/// The process environment forgeup reads, captured once by the binary.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Environment {
    /// `HOME`: the default Forge Home is `$HOME/.local/share/forge`.
    pub home: Option<PathBuf>,
    /// `USER`.
    pub user: Option<OsString>,
    /// `PATH`.
    pub path: Option<OsString>,
    /// `FORGE_HOME`.
    pub forge_home: Option<PathBuf>,
    /// `FORGE_PROFILE`.
    pub forge_profile: Option<OsString>,
}

/// How long forgeup waits for a Tool. Tests shorten these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timing {
    /// How long `start` and `restart` wait for a Tool to be ready.
    pub readiness_deadline: Duration,
    /// The pause between two readiness polls.
    pub poll_interval: Duration,
    /// The timeout of one status request.
    pub status_timeout: Duration,
    /// The timeout of one identity query.
    pub identity_timeout: Duration,
}

impl Default for Timing {
    /// The production settings.
    fn default() -> Self {
        Self {
            readiness_deadline: Duration::from_secs(120),
            poll_interval: Duration::from_millis(200),
            status_timeout: Duration::from_secs(2),
            identity_timeout: Duration::from_secs(5),
        }
    }
}

/// Exit code of a command that succeeded.
pub const SUCCESS: i32 = 0;
/// Exit code of a command that failed.
pub const FAILURE: i32 = 1;
/// Exit code of a usage error (clap's own).
pub const USAGE: i32 = 2;

#[derive(Debug, Parser)]
#[command(
    name = "forgeup",
    about = "The optional Forge Tool Manager: installs Tools and runs them in Profiles"
)]
struct Cli {}

/// Runs one forgeup command and returns its exit code.
///
/// `args` starts with the program name, as `std::env::args_os` does.
pub fn run<I, T>(
    args: I,
    environment: &Environment,
    timing: &Timing,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    // Commands will read these; the skeleton has none yet.
    let _ = (environment, timing);
    match Cli::try_parse_from(args) {
        Ok(Cli {}) => SUCCESS,
        Err(error) => {
            let (out, code): (&mut dyn Write, i32) = if error.use_stderr() {
                (stderr, USAGE)
            } else {
                (stdout, SUCCESS)
            };
            if write!(out, "{}", error.render()).is_err() {
                return FAILURE;
            }
            code
        }
    }
}
