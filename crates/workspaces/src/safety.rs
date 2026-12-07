//! The Worktree Safety Assessment: what removing a Managed Worktree could lose, found offline from
//! its checkout and its Project's Repository. Nothing is fetched, and nothing is changed.
use crate::{
    git::{Git, Outcome},
    ids::Id,
    layout,
    linked::{self, Sides},
    wire::worktree::{Fact, Safety},
};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Assesses the Managed Worktree at a Project's fixed path. `repository` is the Project's
/// Repository, or none when it is missing.
pub(crate) fn assess(
    git: &Git,
    root: &Path,
    slug: &Id,
    id: &Id,
    repository: Option<&Path>,
) -> Safety {
    Safety::of(facts(git, root, slug, id, repository))
}

fn facts(git: &Git, root: &Path, slug: &Id, id: &Id, repository: Option<&Path>) -> Vec<Fact> {
    let path = match checkout(git, root, slug, id, repository) {
        Ok(path) => path,
        Err(fact) => return vec![fact],
    };
    let mut facts = Vec::new();
    match is_dirty(git, &path) {
        Some(true) => facts.push(Fact::Dirty),
        Some(false) => facts.push(Fact::Clean),
        None => facts.push(Fact::GitMetadataInvalid),
    }
    facts.push(match head_in_remote_branch(git, &path) {
        Some(true) => Fact::HeadInRemoteBranch,
        Some(false) => Fact::HeadNotInRemoteBranch,
        None => Fact::HeadContainmentUnknown,
    });
    facts
}

/// The checkout at a Managed Worktree's fixed path, if it is a linked worktree of the Project's
/// Repository rooted there; else the fact that says why not. Only reads: git is asked nothing
/// that could refresh an index.
pub(crate) fn checkout(
    git: &Git,
    root: &Path,
    slug: &Id,
    id: &Id,
    repository: Option<&Path>,
) -> Result<PathBuf, Fact> {
    let Ok(path) = layout::check(root, slug, id) else {
        return Err(Fact::PlacementInvalid);
    };
    // Something that cannot be read is there all the same.
    if matches!(fs::symlink_metadata(&path), Err(error) if error.kind() == ErrorKind::NotFound) {
        return Err(Fact::CheckoutMissing);
    }
    match repository {
        // Registered or not: git's listing is not asked.
        Some(repository)
            if matches!(
                linked::linked_worktree(git, repository, &path, Sides::Directory),
                Ok(Ok(()))
            ) =>
        {
            Ok(path)
        }
        _ => Err(Fact::GitMetadataInvalid),
    }
}

/// Whether the worktree holds work git has not committed: a change to a tracked file, an
/// untracked file, or a tracked file git was told not to look at, which can hide an edit. Ignored
/// files are not work. None when git cannot say.
fn is_dirty(git: &Git, path: &Path) -> Option<bool> {
    // Explicit flags, so that the user's configuration cannot hide anything.
    let status = run(
        git,
        path,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    if !status.is_empty() {
        return Some(true);
    }
    let files = run(git, path, &["ls-files", "-v", "-z"])?;
    // `S` is skip-worktree, and a lowercase tag is assume-unchanged.
    Some(files.split('\0').any(|entry| {
        entry
            .chars()
            .next()
            .is_some_and(|tag| tag == 'S' || tag.is_ascii_lowercase())
    }))
}

/// Whether the HEAD commit is in any remote-tracking branch, from what is already fetched. None
/// when git cannot say, as with an unborn HEAD or a missing commit.
fn head_in_remote_branch(git: &Git, path: &Path) -> Option<bool> {
    run(
        git,
        path,
        &[
            "for-each-ref",
            "--contains",
            "HEAD",
            "--count=1",
            "--format=%(refname)",
            "refs/remotes",
        ],
    )
    .map(|found| !found.is_empty())
}

/// Runs git in the worktree, never in a repository above it. None when it fails.
fn run(git: &Git, path: &Path, args: &[&str]) -> Option<String> {
    match git.run(path, path.parent(), args) {
        Ok(Outcome::Succeeded(output)) => Some(output),
        _ => None,
    }
}
