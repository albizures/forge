//! The selector rules applied to the registered Workspaces and Projects, for every operation that
//! acts in a Workspace.
use super::Shared;
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    selection,
    store::ProjectLink,
    wire::{scope::Scope, workspace::Workspace},
};
use std::path::Path;

/// The Workspace a request means, when it names no Project.
pub(super) fn workspace(shared: &Shared, scope: &Scope) -> Result<Workspace, Failure> {
    match pick(shared, scope)? {
        Some(workspace) => Ok(workspace),
        None => Err(selection::unnamed(cwd(scope)?)),
    }
}

/// The Workspace a new Project Link goes in, and its Project Id. Outside every Workspace Root the
/// Workspace must be named, whichever Workspaces link that Project already.
pub(super) fn new_project(
    shared: &Shared,
    scope: &Scope,
    project: &str,
) -> Result<(Workspace, Id), Failure> {
    let id = selection::project_id(project)?;
    Ok((workspace(shared, scope)?, id))
}

/// The Project Link that a Project Id means.
pub(super) fn project(
    shared: &Shared,
    scope: &Scope,
    project: &str,
) -> Result<ProjectLink, Failure> {
    let id = selection::project_id(project)?;
    match pick(shared, scope)? {
        Some(workspace) => shared.store.project(&workspace, &id),
        None => selection::only(cwd(scope)?, &id, shared.store.project_links(&id)?),
    }
}

/// The Workspace whose root holds the caller's working directory, if one does, whatever the
/// caller names.
pub(super) fn containing(shared: &Shared, scope: &Scope) -> Result<Option<Workspace>, Failure> {
    Ok(selection::containing(&shared.store.workspaces()?, cwd(scope)?).cloned())
}

/// The Workspace the working directory or the caller picks; none outside every Workspace Root when
/// the caller names none.
fn pick(shared: &Shared, scope: &Scope) -> Result<Option<Workspace>, Failure> {
    let named = scope
        .workspace
        .as_deref()
        .map(|named| Id::parse(Kind::Workspace, named))
        .transpose()?;
    selection::workspace(&shared.store.workspaces()?, cwd(scope)?, named.as_ref())
}

fn cwd(scope: &Scope) -> Result<&Path, Failure> {
    let cwd = Path::new(&scope.cwd);
    if !cwd.is_absolute() {
        return Err(Failure::new(
            Word::InvalidPath,
            "the current directory was not sent as an absolute path.",
        ));
    }
    Ok(cwd)
}
