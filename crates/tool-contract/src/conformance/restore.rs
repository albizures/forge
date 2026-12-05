//! The restore no-op checks (a missing directory stays missing; an empty or a stopped daemon's
//! directory loses no entry and still starts), and the restore runs the store checks share.

use std::fs::DirBuilder;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::time::Duration;

use super::daemon::ToolDir;
use super::tree::Tree;
use super::{Evidence, Failure, Rule};
use crate::ToolName;
use crate::client::{self, Exit};

/// How long one `contract restore` run may take.
pub(super) const TIMEOUT: Duration = Duration::from_secs(30);

/// Checks that `contract restore` on a missing directory exits 0 and leaves it missing. `scratch`
/// is an empty directory the check may use.
pub(super) fn check_missing(binary: &Path, scratch: &Path) -> Result<(), Failure> {
    let missing = scratch.join("missing");
    run(binary, &missing, Rule::RestoreMissingDirIsNoOp)?;
    if missing.exists() {
        return Err(Failure::new(
            Rule::RestoreMissingDirIsNoOp,
            Evidence::Mismatch {
                expected: "no directory".to_owned(),
                found: if missing.is_dir() {
                    "a directory".to_owned()
                } else {
                    "a file".to_owned()
                },
            },
        ));
    }
    Ok(())
}

/// Checks that `contract restore` on an empty directory is a no-op, as [`check_no_op`] checks it.
/// `scratch` is a directory the check may use.
pub(super) fn check_empty(binary: &Path, name: &ToolName, scratch: &Path) -> Result<(), Failure> {
    let empty = scratch.join("empty");
    DirBuilder::new()
        .mode(0o700)
        .create(&empty)
        .expect("the helper creates an empty directory");
    check_no_op(binary, name, &empty, Rule::RestoreEmptyDirIsNoOp)
}

/// Fails `rule` unless `contract restore --dir <dir>` exits 0, removes or renames no entry under
/// `dir`, and the next `daemon run` there answers and stops. Restore may take its lock and touch
/// its store's files, so created entries and changed contents are allowed.
pub(super) fn check_no_op(
    binary: &Path,
    name: &ToolName,
    dir: &Path,
    rule: Rule,
) -> Result<(), Failure> {
    let before = Tree::read(dir);
    run(binary, dir, rule)?;
    let removed = before.removed(&Tree::read(dir));
    if !removed.is_empty() {
        return Err(Failure::new(
            rule,
            Evidence::Changed {
                added: Vec::new(),
                removed,
                modified: Vec::new(),
            },
        ));
    }
    let tool = ToolDir::new(binary, name, dir);
    let (daemon, _) = tool.start(rule)?;
    tool.stop(daemon)
}

/// Fails `rule` unless the tree under `dir` is still `before`.
pub(super) fn unchanged(before: &Tree, dir: &Path, rule: Rule) -> Result<(), Failure> {
    match before.changes(&Tree::read(dir)) {
        Some(evidence) => Err(Failure::new(rule, evidence)),
        None => Ok(()),
    }
}

/// Runs `contract restore --dir <dir>` and fails `rule` unless it exits 0.
pub(super) fn run(binary: &Path, dir: &Path, rule: Rule) -> Result<(), Failure> {
    let exit = exit(binary, dir, rule)?;
    if exit.success() {
        Ok(())
    } else {
        Err(Failure::new(rule, Evidence::Exit(exit)))
    }
}

/// Runs `contract restore --dir <dir>` and returns how it exited, failing `rule` if it could not
/// run to its end.
pub(super) fn exit(binary: &Path, dir: &Path, rule: Rule) -> Result<Exit, Failure> {
    client::restore(binary, dir, TIMEOUT)
        .map(|restored| restored.exit)
        .map_err(|error| Failure::new(rule, Evidence::Other(error.to_string())))
}
