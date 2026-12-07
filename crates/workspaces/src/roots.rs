//! Workspace Roots on this machine's filesystem: canonical existing directories, never two names
//! for one place.
use crate::{
    failure::{Failure, Word},
    layout,
    paths::printable,
};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Resolves a root as given to the real directory it names, and refuses what cannot be a root.
pub(crate) fn canonical(given: &Path) -> Result<PathBuf, Failure> {
    let shown = || printable(&given.display().to_string());
    let root = std::fs::canonicalize(given).map_err(|error| match error.kind() {
        ErrorKind::NotFound => {
            Failure::new(Word::RootMissing, format!("{} does not exist.", shown()))
        }
        ErrorKind::NotADirectory => Failure::new(
            Word::RootNotDirectory,
            format!("{} is not a directory.", shown()),
        ),
        _ => Failure::new(
            Word::RootMissing,
            format!("{} cannot be resolved ({error}).", shown()),
        ),
    })?;
    if !root.is_dir() {
        return Err(Failure::new(
            Word::RootNotDirectory,
            format!("{} is not a directory.", shown()),
        ));
    }
    if layout::in_a_worktree_root(&root) {
        return Err(Failure::new(
            Word::RootInWorktreeRoot,
            format!(
                "{} lies inside a Worktree Root ({}), where only Managed Worktrees live.",
                printable(&root.display().to_string()),
                layout::WORKTREE_ROOT
            ),
        ));
    }
    Ok(root)
}

/// How a root lies against another.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Overlap {
    Same,
    Inside,
    Holds,
}

/// Whether two canonical roots overlap, and how the first lies against the second.
pub(crate) fn overlap(root: &Path, other: &Path) -> Option<Overlap> {
    if root == other {
        Some(Overlap::Same)
    } else if root.starts_with(other) {
        Some(Overlap::Inside)
    } else if other.starts_with(root) {
        Some(Overlap::Holds)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Overlap, overlap};
    use std::path::Path;

    #[test]
    fn roots_overlap_by_whole_folders_only() {
        let at = |a: &str, b: &str| overlap(Path::new(a), Path::new(b));
        assert_eq!(at("/a", "/a"), Some(Overlap::Same));
        assert_eq!(at("/a/b", "/a"), Some(Overlap::Inside));
        assert_eq!(at("/a", "/a/b"), Some(Overlap::Holds));
        assert_eq!(at("/ab", "/a"), None);
        assert_eq!(at("/a", "/b"), None);
    }
}
