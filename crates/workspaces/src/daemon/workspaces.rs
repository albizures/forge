//! Registering, listing, moving and removing Workspaces. The filesystem and git are looked at
//! before the store's transaction, which checks the registered roots and the Managed Worktrees.
use super::Shared;
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    paths::printable,
    repositories, roots,
    wire::workspace::{
        AddWorkspace, ListWorkspaces, MoveWorkspace, RemoveWorkspace, Workspace, WorkspaceAdded,
        WorkspaceMoved, WorkspaceRemoved,
    },
};
use std::path::Path;

pub(super) fn add(shared: &Shared, request: &AddWorkspace) -> Result<WorkspaceAdded, Failure> {
    let id = Id::parse(Kind::Workspace, &request.id)?;
    let root = roots::canonical(Path::new(&request.root))?;
    let added = shared.store.add_workspace(&id, text(&root)?)?;
    if added.new {
        tracing::info!(workspace = %id, "workspace added");
    }
    Ok(WorkspaceAdded {
        workspace: added.workspace,
        new: added.new,
    })
}

pub(super) fn list(
    shared: &Shared,
    ListWorkspaces {}: &ListWorkspaces,
) -> Result<Vec<Workspace>, Failure> {
    shared.store.workspaces()
}

/// Re-points a Workspace at a new root, where every Project's Repository must be found at its same
/// relative path. In the mutation lane, so that no create runs at the old root meanwhile.
pub(super) fn r#move(shared: &Shared, request: &MoveWorkspace) -> Result<WorkspaceMoved, Failure> {
    let id = Id::parse(Kind::Workspace, &request.id)?;
    let _lane = shared.mutation_lane();
    let root = roots::canonical(Path::new(&request.root))?;
    let workspace = shared.store.workspace(&id)?;
    if workspace.root == text(&root)? {
        return Ok(WorkspaceMoved {
            workspace,
            moved: false,
        });
    }
    // The root rules first, the Projects' after: checked again as the move is committed.
    shared.store.check_apart(&id, text(&root)?)?;
    let projects = shared.store.projects(&workspace)?;
    for project in &projects {
        let reference = format!("{}/{}", workspace.id, project.slug);
        let found = repositories::check(&shared.git, &root, &root.join(&project.repository))
            .map_err(|failure| Failure {
                message: format!(
                    "the Repository of the Project {reference} is not at {} under the new root: {}",
                    printable(&project.repository),
                    failure.message
                ),
                ..failure
            })?;
        if found != project.repository {
            return Err(Failure::refused(format!(
                "{} under the new root leads to {}, not to a Repository at its own path, so the Project {reference} would not keep its relative path.",
                printable(&project.repository),
                printable(&found)
            )));
        }
    }
    let moved = shared
        .store
        .move_workspace(&workspace, &projects, text(&root)?)?;
    tracing::info!(workspace = %id, "workspace moved");
    Ok(WorkspaceMoved {
        workspace: moved,
        moved: true,
    })
}

/// Removes a Workspace with its Projects. In the mutation lane, so that no create runs in it
/// meanwhile.
pub(super) fn remove(
    shared: &Shared,
    request: &RemoveWorkspace,
) -> Result<WorkspaceRemoved, Failure> {
    let id = Id::parse(Kind::Workspace, &request.id)?;
    let _lane = shared.mutation_lane();
    let removed = shared.store.remove_workspace(&id)?;
    if removed {
        tracing::info!(workspace = %id, "workspace removed");
    }
    Ok(WorkspaceRemoved { id, removed })
}

fn text(root: &Path) -> Result<&str, Failure> {
    root.to_str().ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            "the root resolves to a path that is not UTF-8.",
        )
    })
}
