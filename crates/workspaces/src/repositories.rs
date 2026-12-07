//! Repositories on this machine's filesystem: the top level of a main worktree, inside its
//! Workspace Root and outside every Worktree Root.
use crate::{
    failure::{Failure, Word},
    git::{Git, Outcome},
    layout,
    paths::printable,
};
use std::{io::ErrorKind, path::Path};

/// A Repository's path relative to its Workspace Root, as it is stored: `.` for the root itself.
pub(crate) fn relative(root: &Path, repository: &Path) -> Option<String> {
    let relative = repository.strip_prefix(root).ok()?;
    if relative.as_os_str().is_empty() {
        Some(".".to_owned())
    } else {
        relative.to_str().map(str::to_owned)
    }
}

/// A stored relative path, made absolute under the Workspace Root.
pub(crate) fn absolute(root: &str, relative: &str) -> String {
    if relative == "." {
        root.to_owned()
    } else {
        format!("{root}/{relative}")
    }
}

/// Whether a registered Repository is still there: a directory holding its `.git` directory.
pub(crate) fn is_present(path: &Path) -> bool {
    path.join(".git").is_dir()
}

/// Resolves a path as given to the Repository it names inside a canonical Workspace Root, and
/// refuses what cannot be a Project's Repository. Returns the path relative to the root.
pub(crate) fn check(git: &Git, root: &Path, given: &Path) -> Result<String, Failure> {
    let shown = |path: &Path| printable(&path.display().to_string());
    let path = std::fs::canonicalize(given).map_err(|error| match error.kind() {
        ErrorKind::NotFound => Failure::new(
            Word::PathMissing,
            format!("{} does not exist.", shown(given)),
        ),
        ErrorKind::NotADirectory => not_a_repository(&shown(given), ""),
        _ => Failure::new(
            Word::PathMissing,
            format!("{} cannot be resolved ({error}).", shown(given)),
        ),
    })?;
    let here = shown(&path);
    if !path.starts_with(root) {
        return Err(Failure::new(
            Word::RepositoryOutsideRoot,
            format!(
                "{here} lies outside {}, the Workspace Root. Every Repository lives in its Workspace.",
                shown(root)
            ),
        ));
    }
    if layout::in_a_worktree_root(&path) {
        return Err(Failure::new(
            Word::RepositoryInWorktreeRoot,
            format!(
                "{here} lies inside a Worktree Root ({}), where only Managed Worktrees live.",
                layout::WORKTREE_ROOT
            ),
        ));
    }
    if !path.is_dir() {
        return Err(not_a_repository(&here, ""));
    }
    // No repository above the root counts: one there is not in this Workspace.
    let ceiling = root.parent().unwrap_or(root);
    let bare = match git.run(&path, Some(ceiling), &["rev-parse", "--is-bare-repository"])? {
        Outcome::Succeeded(bare) => bare == "true",
        Outcome::Failed(said) => return Err(not_a_repository(&here, &said)),
    };
    if bare {
        return Err(Failure::new(
            Word::BareRepository,
            format!("{here} is a bare repository, which has no worktree to make worktrees from."),
        ));
    }
    let found = git.run(
        &path,
        Some(ceiling),
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    let found = match found {
        Outcome::Succeeded(found) => found,
        Outcome::Failed(said) => return Err(not_a_repository(&here, &said)),
    };
    let mut lines = found.lines().map(|line| std::fs::canonicalize(line).ok());
    let (Some(Some(top)), Some(Some(git_dir)), Some(Some(common))) =
        (lines.next(), lines.next(), lines.next())
    else {
        return Err(not_a_repository(&here, "git did not name its top level."));
    };
    if top != path {
        return Err(Failure::new(
            Word::NotRepositoryTopLevel,
            format!(
                "{here} is inside the repository at {}, below its top level. Register the top level.",
                shown(&top)
            ),
        ));
    }
    if git_dir != common {
        return Err(Failure::new(
            Word::LinkedWorktree,
            format!(
                "{here} is a linked worktree of the repository at {}. Register the repository's main worktree.",
                shown(common.parent().unwrap_or(&common))
            ),
        ));
    }
    relative(root, &path).ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            format!("{here} resolves to a path that is not UTF-8."),
        )
    })
}

fn not_a_repository(here: &str, said: &str) -> Failure {
    let said = if said.is_empty() {
        String::new()
    } else {
        format!(" git said: {}", printable(said))
    };
    Failure::new(
        Word::NotARepository,
        format!("{here} is no git repository.{said}"),
    )
}
