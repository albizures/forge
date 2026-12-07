//! A `git` wrapper script for fault injection: it hands every command to the real git, except the
//! chosen subcommand, which it can fail, fail after running, or hang on, as a control file says.

use super::World;
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const HANG: Duration = Duration::from_secs(30);

/// How long [`Fault::Slow`] waits before running the subcommand: longer than any time limit of
/// the CLI's in [`super::short`].
pub const SLOW: Duration = Duration::from_millis(1500);

/// The wrapper, at `<world>/bin/git`: first on every caller's `PATH`, so a daemon run as a
/// process uses it, and named in the start config of a daemon run in-process.
pub struct GitWrapper {
    path: PathBuf,
    control: PathBuf,
    hanging: PathBuf,
}

/// What the wrapper does with the chosen subcommand.
#[derive(Clone, Copy)]
pub enum Fault {
    /// Runs it with the real git.
    None,
    /// Fails without running it, saying so on standard error.
    Fail,
    /// Runs it with the real git, then fails anyway, leaving whatever git made.
    FailAfter,
    /// Never returns while the process that ran it lives.
    Hang,
    /// Waits [`SLOW`], then runs it with the real git.
    Slow,
}

/// The message the wrapper fails with.
pub const INJECTED: &str = "fatal: injected failure";

impl GitWrapper {
    /// Writes the wrapper for a subcommand, such as `worktree add`, passing everything through
    /// until told otherwise.
    pub fn install(world: &World, subcommand: &str) -> Self {
        let real = real_program("git");
        let sleep = real_program("sleep");
        let faults = world.root().join("faults");
        std::fs::create_dir_all(&faults).unwrap();
        let wrapper = Self {
            path: world.root().join("bin/git"),
            control: faults.join("git"),
            hanging: faults.join("hanging"),
        };
        wrapper.set(Fault::None);
        // Arguments are `-C <directory> <subcommand> ...`.
        let script = format!(
            r#"#!/bin/sh
fault=none
read -r fault < '{control}'
case " $* " in
*' -C '*' {subcommand} '*) ;;
*) fault=none ;;
esac
case "$fault" in
fail) echo '{INJECTED}' >&2; exit 1 ;;
fail-after) '{real}' "$@"; echo '{INJECTED}' >&2; exit 1 ;;
slow) '{sleep}' {slow} ;;
hang)
    : > '{hanging}'
    # Ends with the daemon that ran it, so that a killed daemon leaves nothing behind.
    while kill -0 "$PPID" 2>/dev/null; do '{sleep}' 0.05; done
    exit 1 ;;
esac
exec '{real}' "$@"
"#,
            control = wrapper.control.display(),
            hanging = wrapper.hanging.display(),
            real = real.display(),
            sleep = sleep.display(),
            slow = SLOW.as_secs_f64(),
        );
        std::fs::write(&wrapper.path, script).unwrap();
        std::fs::set_permissions(&wrapper.path, std::fs::Permissions::from_mode(0o755)).unwrap();
        wrapper
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set(&self, fault: Fault) {
        let text = match fault {
            Fault::None => "none",
            Fault::Fail => "fail",
            Fault::FailAfter => "fail-after",
            Fault::Hang => "hang",
            Fault::Slow => "slow",
        };
        std::fs::write(&self.control, format!("{text}\n")).unwrap();
    }

    /// Waits until a command hangs in the wrapper.
    pub fn wait_until_hanging(&self) {
        let start = Instant::now();
        while !self.hanging.exists() {
            assert!(start.elapsed() < HANG, "nothing hung in the git wrapper");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A program found on the test process's own `PATH`, by its absolute path.
fn real_program(name: &str) -> PathBuf {
    let path = std::env::var_os("PATH").expect("a PATH");
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("no {name} on PATH"))
}
