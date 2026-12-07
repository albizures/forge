//! Registering and listing Workspaces. The filesystem is looked at before the store's
//! transaction, which checks the registered roots.
use super::Shared;
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    roots,
    wire::workspace::{AddWorkspace, ListWorkspaces, Workspace, WorkspaceAdded},
};
use std::path::Path;

pub(super) fn add(shared: &Shared, request: &AddWorkspace) -> Result<WorkspaceAdded, Failure> {
    let id = Id::parse(Kind::Workspace, &request.id)?;
    let root = roots::canonical(Path::new(&request.root))?;
    let root = root.to_str().ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            "the root resolves to a path that is not UTF-8.",
        )
    })?;
    let added = shared.store.add_workspace(&id, root)?;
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
