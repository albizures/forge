//! The store checks, on the directories a Tool's [`Scenarios`] prepare: exit 8 on a store the
//! build cannot run, and `contract restore` on a newer store with and without a backup.

use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use super::daemon::{Daemon, NotStarted};
use super::lifecycle::Place;
use super::tree::Tree;
use super::{Evidence, Failure, Rule, Scenarios, restore};
use crate::client::{self, Exit};
use crate::{NEEDS_OPERATOR_EXIT_CODE, ToolName};

/// Runs the store checks in fresh directories under `scratch`.
pub(super) fn check(
    binary: &Path,
    name: &ToolName,
    scenarios: &dyn Scenarios,
    scratch: &Path,
) -> Result<(), Failure> {
    let newer = prepared(scratch, "newer", |dir| scenarios.newer_store(dir));
    needs_operator(binary, name, &newer, Rule::NewerStoreNeedsOperator)?;
    // The same directory, after `daemon run` refused it, as a rollback finds it.
    restore_fails_unchanged(binary, &newer)?;

    let mut supplied = false;
    let migration = prepared(scratch, "migration", |dir| {
        supplied = scenarios.failing_migration(dir);
    });
    if supplied {
        needs_operator(
            binary,
            name,
            &migration,
            Rule::FailingMigrationNeedsOperator,
        )?;
    }

    let backup = prepared(scratch, "backup", |dir| {
        scenarios.newer_store_with_backup(dir);
    });
    restore::run(binary, &backup, Rule::RestoreNewerWithBackup)?;
    let place = Place {
        binary,
        dir: &backup,
        socket: backup.join(name.socket_file_name()),
    };
    let (daemon, _) = place.start(Rule::RestoredStoreAnswers)?;
    place.stop(daemon)
}

/// A fresh, empty directory at mode 0700 under `scratch`, prepared by `prepare`.
fn prepared(scratch: &Path, name: &str, prepare: impl FnOnce(&Path)) -> PathBuf {
    let dir = scratch.join(name);
    DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .expect("the helper creates a scenario directory");
    prepare(&dir);
    dir
}

/// Fails `rule` unless `daemon run --dir <dir>` exits 8 by itself, without answering, and leaves
/// no socket.
fn needs_operator(binary: &Path, name: &ToolName, dir: &Path, rule: Rule) -> Result<(), Failure> {
    let socket = dir.join(name.socket_file_name());
    match Daemon::start(binary, dir, socket.clone()) {
        Ok((daemon, _)) => {
            drop(daemon);
            Err(Failure::new(
                rule,
                Evidence::Other("`daemon run` started and answered the status query".to_owned()),
            ))
        }
        Err(NotStarted::Exited(exit)) if exit.code == Some(NEEDS_OPERATOR_EXIT_CODE) => {
            if fs::symlink_metadata(&socket).is_ok() {
                Err(Failure::new(
                    rule,
                    Evidence::Other(format!("it exited 8 but made {}", socket.display())),
                ))
            } else {
                Ok(())
            }
        }
        Err(why) => Err(Failure::new(rule, why.into_evidence())),
    }
}

/// Fails unless `contract restore --dir <dir>` exits nonzero, not 8, and leaves the tree under
/// `dir` byte-identical.
fn restore_fails_unchanged(binary: &Path, dir: &Path) -> Result<(), Failure> {
    let rule = Rule::RestoreNewerWithoutBackupFails;
    let before = Tree::read(dir);
    let restored = client::restore(binary, dir, restore::TIMEOUT)
        .map_err(|error| Failure::new(rule, Evidence::Other(error.to_string())))?;
    match restored.status.code() {
        Some(code) if code != 0 && code != NEEDS_OPERATOR_EXIT_CODE => {}
        code => {
            return Err(Failure::new(
                rule,
                Evidence::Exit(Exit {
                    code,
                    stderr_tail: restored.stderr_tail,
                }),
            ));
        }
    }
    restore::unchanged(&before, dir, Rule::RestoreNewerWithoutBackupChangesNothing)
}
