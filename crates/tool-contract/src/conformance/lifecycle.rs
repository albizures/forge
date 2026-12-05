//! The daemon checks: start, modes, status answer, the lock, stale sockets, long paths and stop.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::daemon::{START_TIMEOUT, ToolDir, run_args};
use super::{Evidence, Failure, Rule, is_ordinary_failure, restore};
use crate::client::{Exit, process};
use crate::{Identity, SOCKET_PATH_MAX_BYTES, ToolName};

/// Runs the daemon checks in a fresh directory under `scratch`, and returns that directory, where
/// a daemon has run and stopped.
pub(super) fn check(
    binary: &Path,
    name: &ToolName,
    identity: &Identity,
    scratch: &Path,
) -> Result<PathBuf, Failure> {
    let dir = scratch.join("tool");
    let tool = ToolDir::new(binary, name, &dir);

    let before = now_ms();
    let (daemon, status) = tool.start(Rule::DaemonAnswers)?;
    let after = now_ms();
    mode(&dir, 0o700, Rule::DirectoryMode)?;
    mode(tool.socket(), 0o600, Rule::SocketMode)?;
    if status.identity != *identity {
        return Err(Failure::new(
            Rule::StatusIdentity,
            Evidence::Mismatch {
                expected: json(identity),
                found: json(&status.identity),
            },
        ));
    }
    if !(before..=after).contains(&status.started) {
        return Err(Failure::new(
            Rule::StatusStarted,
            Evidence::Mismatch {
                expected: format!("{before} to {after}"),
                found: status.started.to_string(),
            },
        ));
    }
    ordinary_failure(binary, &dir, Rule::SecondDaemonFails)?;
    restore_fails(binary, &dir)?;
    tool.stop(daemon)?;

    let (daemon, _) = tool.start(Rule::StopReleasesLock)?;
    tool.stop(daemon)?;

    // A listener dropped without removing its file leaves a stale socket, as a crash does.
    drop(UnixListener::bind(tool.socket()).expect("the helper binds a stale socket"));
    let (daemon, _) = tool.start(Rule::StaleSocketReplaced)?;
    tool.stop(daemon)?;

    long_socket_path_fails(binary, name, scratch)?;
    Ok(dir)
}

/// Fails unless `daemon run` on a directory whose socket path is one byte over the limit exits
/// with an ordinary failure, and binds no socket at the truncated path.
fn long_socket_path_fails(binary: &Path, name: &ToolName, scratch: &Path) -> Result<(), Failure> {
    let socket_name = name.socket_file_name();
    // `<scratch>/<dir>/<socket>`, one byte longer than the limit.
    let used = scratch.as_os_str().len() + 2 + socket_name.len();
    let dir_len = (SOCKET_PATH_MAX_BYTES + 1)
        .checked_sub(used)
        .filter(|len| (1..=255).contains(len))
        .unwrap_or_else(|| {
            panic!(
                "the helper's temporary directory {} is too long for the long-path check",
                scratch.display()
            )
        });
    let dir = scratch.join("l".repeat(dir_len));
    ordinary_failure(binary, &dir, Rule::LongSocketPathFails)?;

    let socket = dir.join(socket_name);
    let truncated = &socket.as_os_str().as_bytes()[..SOCKET_PATH_MAX_BYTES];
    let truncated = Path::new(OsStr::from_bytes(truncated));
    if fs::symlink_metadata(truncated).is_ok() {
        return Err(Failure::new(
            Rule::LongSocketPathFails,
            Evidence::Other(format!(
                "it made {}, the socket path cut to {SOCKET_PATH_MAX_BYTES} bytes",
                truncated.display()
            )),
        ));
    }
    Ok(())
}

/// Fails `rule` unless `daemon run --dir <dir>` exits by itself with an ordinary failure.
fn ordinary_failure(binary: &Path, dir: &Path, rule: Rule) -> Result<(), Failure> {
    let finished = process::run(binary, &run_args(dir), START_TIMEOUT).map_err(|error| {
        let evidence = match error {
            process::RunError::Spawn(error) => format!("could not run `daemon run`: {error}"),
            process::RunError::TimedOut(timeout) => {
                format!("`daemon run` was still running after {timeout:?} and was killed")
            }
        };
        Failure::new(rule, Evidence::Other(evidence))
    })?;
    let exit = Exit::from(finished);
    if is_ordinary_failure(&exit) {
        Ok(())
    } else {
        Err(Failure::new(rule, Evidence::Exit(exit)))
    }
}

/// Fails unless `contract restore` on the running daemon's directory fails.
fn restore_fails(binary: &Path, dir: &Path) -> Result<(), Failure> {
    let rule = Rule::RestoreFailsWhileDaemonRuns;
    let exit = restore::exit(binary, dir, rule)?;
    if exit.success() {
        Err(Failure::new(rule, Evidence::Exit(exit)))
    } else {
        Ok(())
    }
}

/// Fails `rule` unless the permission bits of `path` are `expected`.
fn mode(path: &Path, expected: u32, rule: Rule) -> Result<(), Failure> {
    let found = fs::symlink_metadata(path)
        .map_err(|error| {
            Failure::new(
                rule,
                Evidence::Other(format!("could not read {}: {error}", path.display())),
            )
        })?
        .permissions()
        .mode()
        & 0o7777;
    if found == expected {
        Ok(())
    } else {
        Err(Failure::new(
            rule,
            Evidence::Mode {
                path: path.to_owned(),
                found,
            },
        ))
    }
}

/// Milliseconds since the Unix epoch, as the status answer's `started` counts them.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

fn json(identity: &Identity) -> String {
    serde_json::to_string(identity).unwrap_or_else(|error| error.to_string())
}
