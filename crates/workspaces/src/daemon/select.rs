//! The selector rules applied to the registered Workspaces and Projects, for every operation that
//! acts in a Workspace.
use super::Shared;
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    selection::{self, ProjectSelector},
    store::Registration,
    wire::{scope::Scope, workspace::Workspace},
};
use std::path::Path;

/// The Workspace a request means, when it names no Project.
pub(super) fn workspace(shared: &Shared, scope: &Scope) -> Result<Workspace, Failure> {
    required(scope, pick(shared, scope, None)?)
}

/// The Workspace a new Project goes in, and its Slug there. Outside every Workspace Root the
/// Workspace must be named, whichever Workspaces have a Project with that Slug already.
pub(super) fn new_project(
    shared: &Shared,
    scope: &Scope,
    selector: &str,
) -> Result<(Workspace, Id), Failure> {
    let selector = ProjectSelector::parse(selector)?;
    let workspace = required(scope, pick(shared, scope, Some(&selector))?)?;
    Ok((workspace, selector.slug().clone()))
}

/// The registered Project a selector means.
pub(super) fn project(
    shared: &Shared,
    scope: &Scope,
    selector: &str,
) -> Result<Registration, Failure> {
    let selector = ProjectSelector::parse(selector)?;
    let slug = selector.slug();
    match pick(shared, scope, Some(&selector))? {
        Some(workspace) => shared.store.project(&workspace, slug),
        None => selection::only(cwd(scope)?, slug, shared.store.projects_with(slug)?),
    }
}

/// The Workspace whose root holds the caller's working directory, if one does, whatever the
/// caller names.
pub(super) fn containing(shared: &Shared, scope: &Scope) -> Result<Option<Workspace>, Failure> {
    Ok(selection::containing(&shared.store.workspaces()?, cwd(scope)?).cloned())
}

/// The Workspace the working directory or the caller picks; none outside every Workspace Root when
/// the caller names none.
fn pick(
    shared: &Shared,
    scope: &Scope,
    selector: Option<&ProjectSelector>,
) -> Result<Option<Workspace>, Failure> {
    let flag = scope
        .workspace
        .as_deref()
        .map(|flag| Id::parse(Kind::Workspace, flag))
        .transpose()?;
    let named = selection::named(flag, selector)?;
    selection::workspace(&shared.store.workspaces()?, cwd(scope)?, named.as_ref())
}

fn required(scope: &Scope, picked: Option<Workspace>) -> Result<Workspace, Failure> {
    match picked {
        Some(workspace) => Ok(workspace),
        None => Err(selection::unnamed(cwd(scope)?)),
    }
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
