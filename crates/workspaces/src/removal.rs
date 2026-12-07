//! Taking a Managed Worktree off the disk: git's removal, git's registration and lock, and the
//! folder itself when git cannot remove it. Branches are never touched. Every path here is a
//! Managed Worktree's fixed path, checked against the layout before anything is deleted.
use crate::{
    failure::{Failure, Word},
    git::{Git, Outcome},
    ids::Id,
    layout,
    paths::printable,
};
use std::{io::ErrorKind, path::Path};

/// What git's own list of a Repository's worktrees says of a path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Registration {
    /// git has no worktree there.
    Unregistered,
    Registered,
    /// Registered and locked: git keeps it, and so does forge-workspaces.
    Locked,
}

/// How git's registration of a worktree path in a Repository stands.
pub(crate) fn registration(
    git: &Git,
    repository: &Path,
    path: &Path,
) -> Result<Registration, Failure> {
    let listed = match git.run(
        repository,
        repository.parent(),
        &["worktree", "list", "--porcelain", "-z"],
    )? {
        Outcome::Succeeded(listed) => listed,
        Outcome::Failed(said) => return Err(git_failed("list the Repository's worktrees", &said)),
    };
    let wanted = path.to_str();
    let mut found = Registration::Unregistered;
    let mut current = false;
    // One field per NUL; each worktree's fields start with its `worktree <path>`.
    for field in listed.split('\0') {
        if let Some(listed_path) = field.strip_prefix("worktree ") {
            if current {
                break;
            }
            current = Some(listed_path) == wanted;
            if current {
                found = Registration::Registered;
            }
        } else if current && (field == "locked" || field.starts_with("locked ")) {
            found = Registration::Locked;
        }
    }
    Ok(found)
}

/// Has git remove a registered worktree and its folder. Without `force` git refuses a worktree
/// with changes; with it, it removes one anyway, though never a locked one. A failure is git's
/// own text.
pub(crate) fn remove_with_git(
    git: &Git,
    repository: &Path,
    path: &Path,
    force: bool,
) -> Result<Result<(), String>, Failure> {
    let path = text(path)?;
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(path);
    Ok(match git.run(repository, repository.parent(), &args)? {
        Outcome::Succeeded(_) => Ok(()),
        Outcome::Failed(said) => Err(said),
    })
}

/// Drops git's registration of a worktree whose folder is gone, and only that one: unlike
/// `git worktree prune`, no other entry of the Repository is touched.
pub(crate) fn drop_registration(git: &Git, repository: &Path, path: &Path) -> Result<(), Failure> {
    match git.run(
        repository,
        repository.parent(),
        &["worktree", "remove", "--force", text(path)?],
    )? {
        Outcome::Succeeded(_) => Ok(()),
        Outcome::Failed(said) => Err(git_failed(
            "drop the Repository's registration of the removed folder",
            &said,
        )),
    }
}

/// Deletes the folder at a Managed Worktree's fixed path, checking the layout first, so that
/// nothing is deleted through a link or outside it.
pub(crate) fn delete_folder(root: &Path, slug: &Id, id: &Id) -> Result<(), Failure> {
    let path = layout::check(root, slug, id)?;
    match std::fs::remove_dir_all(&path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Failure::refused(format!(
            "{} could not be deleted ({error}).",
            printable(&path.display().to_string())
        ))),
        _ => Ok(()),
    }
}

fn text(path: &Path) -> Result<&str, Failure> {
    path.to_str().ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            "the Managed Worktree's path is not UTF-8.",
        )
    })
}

fn git_failed(what: &str, said: &str) -> Failure {
    Failure::new(
        Word::GitFailed,
        format!("git could not {what}. git said: {}", printable(said)),
    )
}
