//! Recovering a Managed Worktree: registering again a linked worktree of the Project's Repository
//! that is at its fixed path with no row, made by hand or lost from the store. Nothing in git and
//! nothing in the worktree changes: its row is committed, in the state it is adopted in, and the
//! Worktree Root's `.gitignore` is written again if it went missing.
use super::{
    Shared, select,
    worktrees::{Wanted, repository, setup_hook, shown},
};
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    layout,
    linked::{self, Sides},
    paths::printable,
    store::{Begun, ProjectLink, Stored},
    wire::{
        recover::{RecoverWorktree, WorktreeRecovered},
        worktree::State,
    },
};
use std::io::ErrorKind;

pub(super) fn recover(
    shared: &Shared,
    request: &RecoverWorktree,
) -> Result<WorktreeRecovered, Failure> {
    let id = Id::parse(Kind::Worktree, &request.id)?;
    let project = select::project(shared, &request.scope, &request.project)?;
    let repository = repository(&project)?;
    let _lane = shared.mutation_lane();
    let key = project.worktree(id.clone());
    if let Some(state) = shared.store.worktree(&key)? {
        return Err(exists(&project, &id, state));
    }
    let path = layout::check(&key)?;
    if let Err(error) = std::fs::symlink_metadata(&path) {
        let shown = printable(&path.display().to_string());
        return Err(if error.kind() == ErrorKind::NotFound {
            Failure::new(
                Word::PathMissing,
                format!("nothing is at {shown}, so there is no worktree to adopt."),
            )
            .hint(format!(
                "forge-workspaces worktree create {} {id} --branch <branch> --workspace {}",
                project.id, project.workspace.id
            ))
        } else {
            Failure::new(
                Word::PlacementInvalid,
                format!("{shown} cannot be checked ({error})."),
            )
        });
    }
    linked::linked_worktree(&shared.git, &repository, &path, Sides::Both)?
        .map_err(|not_linked| not_linked.failure(&path))?;
    // A hook run on a detached HEAD that failed would leave it `hook-pending` with no branch a
    // create could name to run it again.
    let branch = linked::branch(&shared.git, &path);
    if request.run_hook && branch.is_none() {
        return Err(Failure::new(
            Word::DetachedHead,
            format!(
                "the worktree at {} has a detached HEAD, so its Setup Hook cannot run with a branch that create could repeat. Check out a branch in it first, or recover it without --run-hook.",
                printable(&path.display().to_string())
            ),
        ));
    }
    // Rewrites the `.gitignore` if it went missing.
    layout::prepare(key.root(), &key.project)?;
    let state = if request.run_hook && project.setup_hook.is_some() {
        State::HookPending
    } else {
        State::Ready
    };
    match shared.store.adopt_worktree(&project, &id, state)? {
        Begun::New => {}
        Begun::Existing(state) => return Err(exists(&project, &id, state)),
    }
    tracing::info!(workspace = %key.workspace.id, project = %key.project, worktree = %id, state = state.text(), "worktree recovered");
    let stored = Stored { key, state };
    let worktree = shown(shared, &stored, Some(&repository));
    let setup_hook = match state {
        State::HookPending => setup_hook(
            &project,
            &stored.key,
            &repository,
            &Wanted {
                // Whatever branch it has, which a create rerun names.
                branch: branch.as_deref().unwrap_or_default(),
                base: None,
            },
        ),
        _ => None,
    };
    Ok(WorktreeRecovered {
        worktree,
        setup_hook,
    })
}

/// The Project already has the Managed Worktree, so there is nothing to adopt. An earlier
/// recover of it whose answer was lost took effect.
fn exists(project: &ProjectLink, id: &Id, state: State) -> Failure {
    let (project_id, workspace) = (&project.id, &project.workspace.id);
    Failure::new(
        Word::WorktreeExists,
        format!(
            "the Project {project_id} already has the Managed Worktree {id}, {}, so it is not recovered again.",
            state.text()
        ),
    )
    .hint(format!("forge-workspaces worktree info {project_id} {id} --workspace {workspace}"))
}
