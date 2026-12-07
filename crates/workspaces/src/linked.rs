//! git's side of Managed Worktrees: the linked worktrees of a Project's Repository, their
//! branches and the branch and base rules. Every command is an explicit argument list.
use crate::{
    failure::{Failure, Word},
    git::{Git, Outcome},
    ids::Id,
    layout,
    paths::printable,
};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Refuses a name that cannot be a branch, with git's reason.
pub(crate) fn check_branch(git: &Git, repository: &Path, branch: &str) -> Result<(), Failure> {
    let invalid = |why: &str| {
        Failure::new(
            Word::InvalidBranch,
            format!("{:?} is no branch name{why}.", printable(branch)),
        )
    };
    // It would be read as an option.
    if branch.starts_with('-') {
        return Err(invalid(""));
    }
    match git.run(
        repository,
        ceiling(repository),
        &["check-ref-format", "--branch", branch],
    )? {
        // git expands shorthands such as `@{-1}`; only the name itself is meant.
        Outcome::Succeeded(name) if name == branch => Ok(()),
        Outcome::Succeeded(_) => Err(invalid(": name the branch itself")),
        Outcome::Failed(said) => Err(invalid(&format!(". git said: {}", printable(&said)))),
    }
}

/// Refuses a base that git would read as an option.
pub(crate) fn check_base(base: &str) -> Result<(), Failure> {
    if base.starts_with('-') {
        return Err(Failure::new(
            Word::InvalidBase,
            format!(
                "{:?} is no revision to start a branch from.",
                printable(base)
            ),
        ));
    }
    Ok(())
}

/// Whether a Repository has this branch.
pub(crate) fn branch_exists(git: &Git, repository: &Path, branch: &str) -> Result<bool, Failure> {
    let reference = format!("refs/heads/{branch}");
    Ok(matches!(
        git.run(
            repository,
            ceiling(repository),
            &["rev-parse", "--verify", "--quiet", &reference],
        )?,
        Outcome::Succeeded(_)
    ))
}

/// Makes a linked worktree of a Repository at a path: on a new branch from a base, or on an
/// existing branch with none. A failure is git's own text.
pub(crate) fn add(
    git: &Git,
    repository: &Path,
    path: &Path,
    branch: &str,
    base: Option<&str>,
) -> Result<Result<(), String>, Failure> {
    let path = text(path)?;
    let args: Vec<&str> = match base {
        Some(base) => vec!["worktree", "add", "-b", branch, path, base],
        None => vec!["worktree", "add", path, branch],
    };
    Ok(match git.run(repository, ceiling(repository), &args)? {
        Outcome::Succeeded(_) => Ok(()),
        Outcome::Failed(said) => Err(said),
    })
}

/// The branch checked out in a worktree, read from its HEAD: none when HEAD is detached, or the
/// worktree is missing or no worktree. Only the worktree itself is asked, never an enclosing
/// repository.
pub(crate) fn branch(git: &Git, worktree: &Path) -> Option<String> {
    if !worktree.is_dir() {
        return None;
    }
    match git.run(
        worktree,
        ceiling(worktree),
        &["symbolic-ref", "--quiet", "HEAD"],
    ) {
        Ok(Outcome::Succeeded(reference)) => {
            reference.strip_prefix("refs/heads/").map(str::to_owned)
        }
        _ => None,
    }
}

/// Which sides of git [`linked_worktree`] asks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Sides {
    /// Only the directory's own git, as the safety assessment does: it changes nothing and lists
    /// no worktrees.
    Directory,
    /// The directory's git, and the Repository's, which must have a registration of exactly this
    /// path, as `recover` requires before adopting it.
    Both,
}

/// Why a directory is no linked worktree of a Repository rooted at the directory itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum NotLinked {
    /// git finds no worktree there, and said this.
    NoWorktree(String),
    /// A worktree git cannot place, one rooted elsewhere, or one whose `.git` is no file.
    Unplaced,
    /// A repository of its own.
    OwnRepository,
    /// A linked worktree of the repository whose common git directory is this.
    OtherRepository(PathBuf),
    /// The Repository has no registration of this path, as if it was moved there by hand.
    Unregistered,
}

/// Whether a directory is a linked worktree of a Repository, rooted at the directory: its own git,
/// asked without looking above it, finds a worktree whose top level is the directory, whose
/// `.git` is a file, and whose common git directory is the Repository's. With [`Sides::Both`],
/// the Repository must also have it registered at exactly this path. Changes nothing.
pub(crate) fn linked_worktree(
    git: &Git,
    repository: &Path,
    path: &Path,
    sides: Sides,
) -> Result<Result<(), NotLinked>, Failure> {
    let found = match git.run(
        path,
        ceiling(path),
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )? {
        Outcome::Succeeded(found) => found,
        Outcome::Failed(said) => return Ok(Err(NotLinked::NoWorktree(said))),
    };
    let mut lines = found.lines().map(|line| fs::canonicalize(line).ok());
    let (Some(Some(top)), Some(Some(own)), Some(Some(common))) =
        (lines.next(), lines.next(), lines.next())
    else {
        return Ok(Err(NotLinked::Unplaced));
    };
    if own == common {
        return Ok(Err(NotLinked::OwnRepository));
    }
    if fs::canonicalize(repository.join(".git")).ok().as_ref() != Some(&common) {
        return Ok(Err(NotLinked::OtherRepository(common)));
    }
    let dot_git = fs::symlink_metadata(path.join(".git"));
    if top != path || !dot_git.is_ok_and(|metadata| metadata.is_file()) {
        return Ok(Err(NotLinked::Unplaced));
    }
    if sides == Sides::Both && registration(git, repository, path)? == GitRegistration::Unregistered
    {
        return Ok(Err(NotLinked::Unregistered));
    }
    Ok(Ok(()))
}

impl NotLinked {
    /// The refusal for adopting the directory at `path`: `not-a-repository` for no worktree,
    /// else `not-a-linked-worktree`.
    pub(crate) fn failure(self, path: &Path) -> Failure {
        let shown = printable(&path.display().to_string());
        let not_linked = |why: &str| {
            Failure::new(
                Word::NotALinkedWorktree,
                format!("{shown} is {why}, not a linked worktree of the Project's Repository."),
            )
        };
        match self {
            Self::NoWorktree(said) => Failure::new(
                Word::NotARepository,
                format!(
                    "{shown} is no git worktree, so it cannot be adopted. git said: {}",
                    printable(&said)
                ),
            ),
            Self::Unplaced => not_linked("a worktree git cannot place at its own path"),
            Self::OwnRepository => not_linked("a repository of its own"),
            Self::OtherRepository(common) => not_linked(&format!(
                "a linked worktree of the repository at {}",
                printable(&common.display().to_string())
            )),
            Self::Unregistered => not_linked(
                "a worktree the Repository has no registration of, as if it was moved there by hand",
            )
            .hint(format!("git -C {shown} worktree repair")),
        }
    }
}

/// What a Repository's git has registered at a worktree path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GitRegistration {
    /// Nothing.
    Unregistered,
    /// A linked worktree, whether or not its folder is still there.
    Registered,
    /// A linked worktree that git has locked, which nothing may delete.
    Locked,
}

/// What a Repository's git has registered at a worktree path, read from
/// `git worktree list --porcelain -z`.
pub(crate) fn registration(
    git: &Git,
    repository: &Path,
    path: &Path,
) -> Result<GitRegistration, Failure> {
    let path = text(path)?;
    Ok(registered_at(&listing(git, repository)?, path))
}

/// A worktree a Repository's git has registered, its main worktree included.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Registered {
    /// As git holds it: absolute.
    pub(crate) path: String,
    pub(crate) locked: bool,
}

/// Every worktree a Repository's git has registered, read from
/// `git worktree list --porcelain -z`, which changes nothing.
pub(crate) fn registrations(git: &Git, repository: &Path) -> Result<Vec<Registered>, Failure> {
    Ok(entries(&listing(git, repository)?))
}

fn listing(git: &Git, repository: &Path) -> Result<String, Failure> {
    match git.run(
        repository,
        ceiling(repository),
        &["worktree", "list", "--porcelain", "-z"],
    )? {
        Outcome::Succeeded(listing) => Ok(listing),
        Outcome::Failed(said) => Err(Failure::new(
            Word::GitFailed,
            format!(
                "git could not list the worktrees of {}. git said: {}",
                printable(&repository.display().to_string()),
                printable(&said)
            ),
        )),
    }
}

/// Finds a path in a NUL-separated worktree listing.
fn registered_at(listing: &str, path: &str) -> GitRegistration {
    match entries(listing)
        .into_iter()
        .find(|entry| entry.path == path)
    {
        None => GitRegistration::Unregistered,
        Some(Registered { locked: true, .. }) => GitRegistration::Locked,
        Some(_) => GitRegistration::Registered,
    }
}

/// The worktrees in a NUL-separated worktree listing: one field per line of the porcelain form,
/// each worktree's fields ended by an empty one.
fn entries(listing: &str) -> Vec<Registered> {
    let mut found: Vec<Registered> = Vec::new();
    let mut here = false;
    for field in listing.split('\0') {
        if let Some(at) = field.strip_prefix("worktree ") {
            found.push(Registered {
                path: at.to_owned(),
                locked: false,
            });
            here = true;
        } else if field.is_empty() {
            here = false;
        } else if here
            && (field == "locked" || field.starts_with("locked "))
            && let Some(last) = found.last_mut()
        {
            last.locked = true;
        }
    }
    found
}

/// Deletes whatever is at a Managed Worktree's fixed path, and git's registration of it in the
/// Project's Repository, after checking the layout again: never through a link, never outside the
/// layout, and never a worktree git has locked (`worktree-locked`). With no Repository, git cannot
/// be asked, and only the folder is deleted.
pub(crate) fn discard(
    git: &Git,
    repository: Option<&Path>,
    root: &Path,
    slug: &Id,
    id: &Id,
) -> Result<(), Failure> {
    let path = layout::check(root, slug, id)?;
    let shown = || printable(&path.display().to_string());
    let registration = match repository {
        Some(repository) => registration(git, repository, &path)?,
        None => GitRegistration::Unregistered,
    };
    if let (Some(repository), GitRegistration::Locked) = (repository, registration) {
        return Err(locked(repository, &path));
    }
    // `remove_dir_all` deletes links inside the folder, never what they point at.
    match fs::remove_dir_all(&path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            return Err(Failure::refused(format!(
                "{} could not be deleted ({error}).",
                shown()
            )));
        }
        _ => {}
    }
    if let (Some(repository), GitRegistration::Registered) = (repository, registration) {
        // Only this registration: `git worktree prune` would drop others too.
        if let Outcome::Failed(said) = git.run(
            repository,
            ceiling(repository),
            &["worktree", "remove", "--force", text(&path)?],
        )? {
            return Err(Failure::new(
                Word::GitFailed,
                format!(
                    "git could not drop its registration of {}. git said: {}",
                    shown(),
                    printable(&said)
                ),
            ));
        }
    }
    Ok(())
}

/// The refusal for a worktree git has locked: nothing deletes it, `--force` included.
pub(crate) fn locked(repository: &Path, path: &Path) -> Failure {
    let path = printable(&path.display().to_string());
    Failure::new(
        Word::WorktreeLocked,
        format!(
            "git has the worktree at {path} locked, so nothing deletes it. Unlock it with git -C {} worktree unlock {path} first, or move what you need out of it.",
            printable(&repository.display().to_string())
        ),
    )
}

/// Has git remove a registered linked worktree and its folder, never its branch. Without `force`
/// git refuses one with changes; with it, git removes one anyway, though never a locked one. A
/// failure is git's own text.
pub(crate) fn remove(
    git: &Git,
    repository: &Path,
    path: &Path,
    force: bool,
) -> Result<Result<(), String>, Failure> {
    let path = text(path)?;
    let args: &[&str] = if force {
        &["worktree", "remove", "--force", path]
    } else {
        &["worktree", "remove", path]
    };
    Ok(match git.run(repository, ceiling(repository), args)? {
        Outcome::Succeeded(_) => Ok(()),
        Outcome::Failed(said) => Err(said),
    })
}

fn text(path: &Path) -> Result<&str, Failure> {
    path.to_str().ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            "the Managed Worktree's path is not UTF-8.",
        )
    })
}

/// Stops git's search for a repository above a directory.
fn ceiling(directory: &Path) -> Option<&Path> {
    directory.parent()
}

#[cfg(test)]
mod tests {
    use super::{GitRegistration, registered_at};

    #[test]
    fn a_registration_is_found_by_its_exact_path_with_its_lock() {
        let listing = "worktree /r\0HEAD 1\0branch refs/heads/main\0\0\
                       worktree /w/a\0HEAD 1\0branch refs/heads/a\0\0\
                       worktree /w/b\0HEAD 1\0detached\0locked\0\0\
                       worktree /w/c\0HEAD 1\0branch refs/heads/c\0locked mine\0prunable gone\0";
        assert_eq!(registered_at(listing, "/w/a"), GitRegistration::Registered);
        assert_eq!(registered_at(listing, "/w/b"), GitRegistration::Locked);
        assert_eq!(registered_at(listing, "/w/c"), GitRegistration::Locked);
        assert_eq!(registered_at(listing, "/w"), GitRegistration::Unregistered);
        assert_eq!(
            registered_at(listing, "/w/a/x"),
            GitRegistration::Unregistered
        );
    }
}
