//! Where Managed Worktrees live: the Worktree Root `<workspace-root>/.forge-workspaces/`, holding
//! `<project-id>/<worktree-id>`. Paths are derived here and nowhere else, and nothing is created or
//! removed in the layout before it is checked here.
use crate::{
    failure::{Failure, Word},
    ids::Id,
    paths::printable,
    suggest,
    wire::workspace::Workspace,
};
use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

/// The Worktree Root's name inside a Workspace Root.
pub(crate) const WORKTREE_ROOT: &str = ".forge-workspaces";

/// The file that keeps the Worktree Root out of an enclosing repository's status, and what it
/// holds.
const GITIGNORE: &str = ".gitignore";
const IGNORE_EVERYTHING: &str = "*\n";

/// Whether a canonical path is a Worktree Root or lies inside one, whichever Workspace's it is.
pub(crate) fn in_a_worktree_root(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == OsStr::new(WORKTREE_ROOT))
}

/// A Workspace's Worktree Root.
pub(crate) fn worktree_root(root: &Path) -> PathBuf {
    root.join(WORKTREE_ROOT)
}

/// Which Managed Worktree: its Project Link, by Workspace and Project Id, and its Worktree Id, each
/// named, so that a Project Id and a Worktree Id are never swapped.
#[derive(Clone, Debug)]
pub(crate) struct WorktreeKey {
    pub(crate) workspace: Workspace,
    pub(crate) project: Id,
    pub(crate) id: Id,
}

impl WorktreeKey {
    /// The Workspace Root.
    pub(crate) fn root(&self) -> &Path {
        Path::new(&self.workspace.root)
    }

    /// Its fixed path, unchecked: [`check`] checks it.
    pub(crate) fn path(&self) -> PathBuf {
        worktree_root(self.root())
            .join(self.project.as_str())
            .join(self.id.as_str())
    }

    /// The `worktree` command to suggest for it, such as `info`, with these flags.
    pub(crate) fn command(&self, name: &str, flags: &[&str]) -> String {
        let words = ["worktree", name, self.project.as_str(), self.id.as_str()];
        suggest::in_workspace(&self.workspace.id, &[&words, flags].concat())
    }
}

/// The Managed Worktree whose fixed path holds a canonical path inside a Workspace Root, if the
/// path is that deep in the Worktree Root and both parts follow the id rule.
pub(crate) fn locate(workspace: &Workspace, path: &Path) -> Option<WorktreeKey> {
    let mut parts = path.strip_prefix(&workspace.root).ok()?.components();
    if parts.next()? != Component::Normal(OsStr::new(WORKTREE_ROOT)) {
        return None;
    }
    let mut id = || {
        let Component::Normal(part) = parts.next()? else {
            return None;
        };
        Id::try_from(part.to_str()?.to_owned()).ok()
    };
    Some(WorktreeKey {
        workspace: workspace.clone(),
        project: id()?,
        id: id()?,
    })
}

/// Checks the layout from the Workspace Root down to a Managed Worktree's path: the root is
/// still its canonical path, and nothing on the way is a symbolic link, dangling or not, or other
/// than a directory. What does not exist yet passes. Returns the worktree's path.
pub(crate) fn check(key: &WorktreeKey) -> Result<PathBuf, Failure> {
    let root = key.root();
    let shown = |path: &Path| printable(&path.display().to_string());
    match fs::canonicalize(root) {
        Ok(canonical) if canonical == root => {}
        _ => {
            return Err(Failure::new(
                Word::PlacementInvalid,
                format!(
                    "the Workspace Root {} no longer resolves to itself, so nothing is made under it.",
                    shown(root)
                ),
            ));
        }
    }
    let path = key.path();
    for step in [
        worktree_root(root),
        worktree_root(root).join(key.project.as_str()),
        path.clone(),
    ] {
        let metadata = match fs::symlink_metadata(&step) {
            Ok(metadata) => metadata,
            // Nothing below it can exist either.
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(error) => {
                return Err(Failure::new(
                    Word::PlacementInvalid,
                    format!("{} cannot be checked ({error}).", shown(&step)),
                ));
            }
        };
        if metadata.file_type().is_symlink() {
            return Err(Failure::new(
                Word::PlacementInvalid,
                format!(
                    "{} is a symbolic link. Managed Worktrees are only made, kept and removed at their fixed path, never through a link.",
                    shown(&step)
                ),
            ));
        }
        if !metadata.is_dir() {
            return Err(Failure::new(
                Word::PlacementInvalid,
                format!(
                    "{} is not a directory, so no Managed Worktree can be there.",
                    shown(&step)
                ),
            ));
        }
    }
    Ok(path)
}

/// Makes the Worktree Root and a Project's folder in a checked layout, and the Worktree Root's
/// `.gitignore` whenever it is missing.
pub(crate) fn prepare(root: &Path, project: &Id) -> Result<(), Failure> {
    let worktree_root = worktree_root(root);
    for directory in [worktree_root.clone(), worktree_root.join(project.as_str())] {
        match fs::create_dir(&directory) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                return Err(cannot_make(&directory, &error));
            }
            _ => {}
        }
    }
    let gitignore = worktree_root.join(GITIGNORE);
    // Never through a link, and never over what is there.
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&gitignore)
    {
        Ok(mut file) => file
            .write_all(IGNORE_EVERYTHING.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|error| cannot_make(&gitignore, &error)),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(cannot_make(&gitignore, &error)),
    }
}

/// What the Worktree Root's `.gitignore` is, looked at without following a link.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Ignore {
    /// It holds `*`, as it was written.
    Intact,
    Missing,
    /// It holds something else, or is no plain file.
    Altered,
}

/// The `.gitignore` of a Worktree Root that is a directory, and what it is. Reads only.
pub(crate) fn ignore_file(root: &Path) -> (PathBuf, Ignore) {
    let path = worktree_root(root).join(GITIGNORE);
    let ignore = match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ignore::Missing,
        Ok(metadata) if metadata.is_file() => match fs::read_to_string(&path) {
            Ok(held) if held == IGNORE_EVERYTHING => Ignore::Intact,
            _ => Ignore::Altered,
        },
        _ => Ignore::Altered,
    };
    (path, ignore)
}

/// The rule its `.gitignore` holds, as it is shown.
pub(crate) const IGNORE_RULE: &str = "*";

fn cannot_make(path: &Path, error: &std::io::Error) -> Failure {
    Failure::refused(format!(
        "{} could not be made ({error}).",
        printable(&path.display().to_string())
    ))
}

#[cfg(test)]
mod tests {
    use super::{in_a_worktree_root, locate};
    use crate::wire::workspace::Workspace;
    use std::path::Path;

    #[test]
    fn any_folder_named_like_a_worktree_root_counts() {
        assert!(in_a_worktree_root(Path::new("/w/.forge-workspaces")));
        assert!(in_a_worktree_root(Path::new(
            "/w/.forge-workspaces/forge/t1"
        )));
        assert!(!in_a_worktree_root(Path::new("/w/forge-workspaces")));
        assert!(!in_a_worktree_root(Path::new("/w/.forge-workspaces-x")));
    }

    #[test]
    fn a_path_is_located_in_the_managed_worktree_whose_fixed_path_holds_it() {
        let workspace = Workspace {
            id: "w".to_owned().try_into().unwrap(),
            root: "/w".to_owned(),
        };
        let at = |path: &str| {
            locate(&workspace, Path::new(path)).map(|key| format!("{} {}", key.project, key.id))
        };
        assert_eq!(
            at("/w/.forge-workspaces/forge/t1").as_deref(),
            Some("forge t1")
        );
        assert_eq!(
            at("/w/.forge-workspaces/forge/t1/src/deep").as_deref(),
            Some("forge t1")
        );
        assert_eq!(at("/w/.forge-workspaces/forge"), None);
        assert_eq!(at("/w/.forge-workspaces/forge/.hidden"), None);
        assert_eq!(at("/w/forge/t1/x"), None);
        assert_eq!(at("/other/.forge-workspaces/forge/t1"), None);
    }
}
