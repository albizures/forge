//! The restore checks that need no store: a missing or an empty directory is left as it was.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{Evidence, Failure, Rule};
use crate::client::{self, Exit, Restored};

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

/// Runs `contract restore --dir <dir>` and fails `rule` unless it exits 0.
pub(super) fn run(binary: &Path, dir: &Path, rule: Rule) -> Result<Restored, Failure> {
    let restored = client::restore(binary, dir, TIMEOUT)
        .map_err(|error| Failure::new(rule, Evidence::Other(error.to_string())))?;
    if restored.status.success() {
        Ok(restored)
    } else {
        Err(Failure::new(
            rule,
            Evidence::Exit(Exit {
                code: restored.status.code(),
                stderr_tail: restored.stderr_tail,
            }),
        ))
    }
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
