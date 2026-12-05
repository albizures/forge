//! The restore no-op checks (a missing, an empty, or a stopped daemon's directory is left as it
//! was), and the restore runs the store checks share.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::tree::Tree;
use super::{Evidence, Failure, Rule};
use crate::client::{self, Exit};

/// How long one `contract restore` run may take.
pub(super) const TIMEOUT: Duration = Duration::from_secs(30);

/// Checks that `contract restore` on a missing and on an empty directory exits 0 and changes
/// nothing. `scratch` is an empty directory the check may use.
pub(super) fn check_no_op(binary: &Path, scratch: &Path) -> Result<(), Failure> {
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

    let empty = scratch.join("empty");
    fs::create_dir(&empty).expect("the helper creates an empty directory");
    run(binary, &empty, Rule::RestoreEmptyDirIsNoOp)?;
    let entries = entries(&empty);
    if !entries.is_empty() {
        return Err(Failure::new(
            Rule::RestoreEmptyDirIsNoOp,
            Evidence::Mismatch {
                expected: "an empty directory".to_owned(),
                found: entries.join(", "),
            },
        ));
    }
    Ok(())
}

/// Fails `rule` unless `contract restore --dir <dir>` exits 0 and leaves the tree under `dir`
/// byte-identical.
pub(super) fn check_unchanged(binary: &Path, dir: &Path, rule: Rule) -> Result<(), Failure> {
    let before = Tree::read(dir);
    run(binary, dir, rule)?;
    unchanged(&before, dir, rule)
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

/// The names in `dir`, sorted. A directory that cannot be read lists as its error.
fn entries(dir: &Path) -> Vec<String> {
    let mut names = match fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|entry| match entry {
                Ok(entry) => entry.file_name().to_string_lossy().into_owned(),
                Err(error) => format!("<unreadable: {error}>"),
            })
            .collect::<Vec<_>>(),
        Err(error) => vec![format!("<unreadable: {error}>")],
    };
    names.sort();
    names
}
