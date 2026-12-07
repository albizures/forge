//! git's side of Managed Worktrees: the linked worktrees of a Project's Repository, their
//! branches and the branch and base rules. Every command is an explicit argument list.
use crate::{
    failure::{Failure, Word},
    git::{Git, Outcome},
    paths::printable,
};
use std::path::Path;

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
    let path = path.to_str().ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            "the Managed Worktree's path is not UTF-8.",
        )
    })?;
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

/// Stops git's search for a repository above a directory.
fn ceiling(directory: &Path) -> Option<&Path> {
    directory.parent()
}
