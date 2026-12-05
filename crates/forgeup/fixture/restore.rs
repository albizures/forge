//! `contract restore --dir <dir>`: put back the newest backup this build can open, in place of a
//! newer store.

use std::path::Path;
use std::process::ExitCode;

use crate::daemon::lock;
use crate::store::{Outcome, Store};
use crate::trailer::Build;

/// Restores the store in `dir` for `build`, prints one line on stdout, and returns the exit code.
pub fn run(dir: &Path, build: &Build) -> ExitCode {
    // Checked before the lock, which would create the directory.
    if !dir.is_dir() {
        println!("nothing to restore: {} does not exist", dir.display());
        return ExitCode::SUCCESS;
    }
    let _lock = match lock(dir) {
        Ok(lock) => lock,
        Err(why) => {
            println!("cannot restore: {why}");
            return ExitCode::FAILURE;
        }
    };
    match Store::new(dir).restore(build) {
        Ok(Outcome::NoOp(line) | Outcome::Restored(line)) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Ok(Outcome::NoBackup(line)) => {
            println!("{line}");
            ExitCode::FAILURE
        }
        Err(error) => {
            println!("cannot restore: {error}");
            ExitCode::FAILURE
        }
    }
}
