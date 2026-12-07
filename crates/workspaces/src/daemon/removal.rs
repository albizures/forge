//! Removing a Managed Worktree, in the mutation lane: its safety is assessed, then the folder and
//! git's registration go, and the row is deleted once the folder is gone. The branch is kept.
use super::{
    Shared, select,
    worktrees::{present_repository, shown, unknown},
};
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    linked::{self, GitRegistration},
    paths::printable,
    store::Stored,
    wire::worktree::{Fact, RemoveWorktree, Worktree, WorktreeRemoved},
};
use std::path::{Path, PathBuf};

pub(super) fn remove(
    shared: &Shared,
    request: &RemoveWorktree,
) -> Result<WorktreeRemoved, Failure> {
    let id = Id::parse(Kind::Worktree, &request.id)?;
    let project = select::project(shared, &request.scope, &request.project)?;
    let _lane = shared.mutation_lane();
    let Some(state) = shared
        .store
        .worktree(&project.workspace, &project.slug, &id)?
    else {
        return Err(unknown(&project, &id));
    };
    let repository = present_repository(&project.workspace, &project.repository);
    let stored = Stored {
        workspace: project.workspace,
        slug: project.slug,
        id,
        state,
    };
    let worktree = shown(shared, &stored, repository.as_deref());
    let safety = &worktree.safety;
    if !request.force && !safety.removable {
        return Err(unsafe_removal(&worktree));
    }
    // Through a link or past something that is not a folder, nothing is touched: the row alone
    // goes.
    let deleted_folder = !safety.has(Fact::PlacementInvalid)
        && take_off_disk(
            shared,
            &stored,
            &worktree,
            repository.as_deref(),
            request.force,
        )?;
    shared
        .store
        .delete_worktree(&stored.workspace, &stored.slug, &stored.id)?;
    tracing::info!(
        workspace = %stored.workspace.id,
        project = %stored.slug,
        worktree = %stored.id,
        forced = request.force,
        "worktree removed"
    );
    Ok(WorktreeRemoved {
        worktree,
        deleted_folder,
    })
}

/// Removes the folder and git's registration of it, refusing a locked worktree. Returns whether a
/// folder was deleted.
fn take_off_disk(
    shared: &Shared,
    stored: &Stored,
    worktree: &Worktree,
    repository: Option<&Path>,
    force: bool,
) -> Result<bool, Failure> {
    let path = PathBuf::from(&worktree.path);
    let missing = worktree.safety.has(Fact::CheckoutMissing);
    // Without a Repository, its registration and any lock went with it.
    if let Some(repository) = repository {
        let registration = linked::registration(&shared.git, repository, &path)?;
        if registration == GitRegistration::Locked {
            return Err(locked(worktree, repository));
        }
        let usable = !missing && !worktree.safety.has(Fact::GitMetadataInvalid);
        if registration == GitRegistration::Registered && usable {
            match linked::remove(&shared.git, repository, &path, force)? {
                Ok(()) => return Ok(true),
                Err(said) if !force => {
                    return Err(Failure::new(
                        Word::GitFailed,
                        format!(
                            "git could not remove the Managed Worktree {} {}. git said: {}",
                            worktree.project,
                            worktree.id,
                            printable(&said)
                        ),
                    ));
                }
                // Forced: the folder is deleted directly below.
                Err(said) => {
                    tracing::info!(said = printable(&said), "git could not remove a worktree");
                }
            }
        }
    }
    // The folder, if any, then git's registration of it.
    let root = Path::new(&stored.workspace.root);
    linked::discard(&shared.git, repository, root, &stored.slug, &stored.id)?;
    Ok(!missing)
}

fn unsafe_removal(worktree: &Worktree) -> Failure {
    let blockers: Vec<&str> = worktree
        .safety
        .blockers
        .iter()
        .map(|fact| fact.text())
        .collect();
    Failure::new(
        Word::UnsafeRemoval,
        format!(
            "the Managed Worktree {} {} could lose work if it were removed ({}). Nothing was removed; --force removes it anyway, and keeps its branch.",
            worktree.project,
            worktree.id,
            blockers.join(", ")
        ),
    )
    .hint(format!(
        "forge-workspaces worktree info {} {}",
        worktree.project, worktree.id
    ))
}

fn locked(worktree: &Worktree, repository: &Path) -> Failure {
    let path = printable(&worktree.path);
    Failure::new(
        Word::WorktreeLocked,
        format!(
            "git has the Managed Worktree {} {} at {path} locked, so it is not removed, even with --force. Unlock it with git -C {} worktree unlock {path} first.",
            worktree.project,
            worktree.id,
            printable(&repository.display().to_string())
        ),
    )
}
