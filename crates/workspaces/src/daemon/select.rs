//! The selector rules applied to the registered Workspaces and Projects, for every operation that
//! acts in a Workspace.
use super::Shared;
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    selection::{self, ProjectSelector, Selecting},
    store::Registration,
    wire::{scope::Scope, workspace::Workspace},
};
use std::path::Path;

/// The Workspace a request means, when it names no Project.
pub(super) fn workspace(shared: &Shared, scope: &Scope) -> Result<Workspace, Failure> {
    pick(shared, scope, Selecting::Workspace)
}

/// The Workspace a Project selector means, and the Slug it names there, whether or not that
/// Project is registered yet.
pub(super) fn slug(
    shared: &Shared,
    scope: &Scope,
    selector: &str,
) -> Result<(Workspace, Id), Failure> {
    let selector = ProjectSelector::parse(selector)?;
    let workspace = pick(shared, scope, Selecting::Project(&selector))?;
    Ok((workspace, selector.slug().clone()))
}

/// The registered Project a selector means.
pub(super) fn project(
    shared: &Shared,
    scope: &Scope,
    selector: &str,
) -> Result<Registration, Failure> {
    let (workspace, slug) = slug(shared, scope, selector)?;
    shared.store.project(&workspace, &slug)
}

/// The Workspace whose root holds the caller's working directory, if one does, whatever the
/// caller names.
pub(super) fn containing(shared: &Shared, scope: &Scope) -> Result<Option<Workspace>, Failure> {
    Ok(selection::containing(&shared.store.workspaces()?, cwd(scope)?).cloned())
}

fn pick(shared: &Shared, scope: &Scope, selecting: Selecting<'_>) -> Result<Workspace, Failure> {
    let flag = scope
        .workspace
        .as_deref()
        .map(|flag| Id::parse(Kind::Workspace, flag))
        .transpose()?;
    selection::workspace(
        &shared.store.workspaces()?,
        cwd(scope)?,
        flag.as_ref(),
        selecting,
    )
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
