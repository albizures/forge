//! The selector rules: which Workspace, and which Project Link in it, a request means.
//!
//! A Project is named by its Project Id alone, and only the global flag `--workspace <id>` names a
//! Workspace. The caller's canonical working directory picks the Workspace Root containing it.
//! Inside a root, only that root's Workspace may be named. Outside every root, a Project that only
//! one Workspace links is enough; otherwise a Workspace must be named.
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind},
    paths::printable,
    store::ProjectLink,
    wire::workspace::Workspace,
};
use std::path::Path;

/// The Project Id a caller gave. One written `<workspace>/<project>`, as Projects once were, is
/// refused with the flag that names the Workspace instead.
pub(crate) fn project_id(text: &str) -> Result<Id, Failure> {
    Id::parse(Kind::Project, text).map_err(|mut failure| {
        let parts = text.split_once('/').and_then(|(workspace, project)| {
            Some((
                Id::parse(Kind::Workspace, workspace).ok()?,
                Id::parse(Kind::Project, project).ok()?,
            ))
        });
        if let Some((workspace, project)) = parts {
            failure.message = format!(
                "{} Name the Workspace apart: {project} --workspace {workspace}.",
                failure.message
            );
        }
        failure
    })
}

/// Picks the Workspace a request means, from the registered ones, the caller's canonical working
/// directory and the Workspace it names. None outside every Workspace Root when it names none:
/// then a Project's Project Links may decide, else it is [`unnamed`].
pub(crate) fn workspace(
    registered: &[Workspace],
    cwd: &Path,
    named: Option<&Id>,
) -> Result<Option<Workspace>, Failure> {
    match (containing(registered, cwd), named) {
        (Some(here), Some(id)) if here.id != *id => Err(Failure::new(
            Word::OtherWorkspace,
            format!(
                "the current directory is inside {}, the root of Workspace {}, and --workspace names Workspace {id}. Inside a Workspace Root only its own Workspace can be selected.",
                printable(&here.root),
                here.id
            ),
        )),
        (Some(here), _) => Ok(Some(here.clone())),
        (None, Some(id)) => registered
            .iter()
            .find(|workspace| workspace.id == *id)
            .cloned()
            .map(Some)
            .ok_or_else(|| {
                Failure::new(
                    Word::UnknownWorkspace,
                    format!("no Workspace {id} is registered on this machine."),
                )
                .hint("forge-workspaces workspace list")
            }),
        (None, None) => Ok(None),
    }
}

/// Picks the Project Link a Project Id means outside every Workspace Root when no Workspace is
/// named, from all that Project has on this machine: the only one there is.
pub(crate) fn only(
    cwd: &Path,
    id: &Id,
    mut project_links: Vec<ProjectLink>,
) -> Result<ProjectLink, Failure> {
    if project_links.len() > 1 {
        let candidates: Vec<&str> = project_links
            .iter()
            .map(|project| project.workspace.id.as_str())
            .collect();
        return Err(Failure::new(
            Word::AmbiguousWorkspace,
            format!(
                "{} is inside no Workspace Root, and several Workspaces have the Project {id}: {}. Choose one with --workspace <workspace-id>.",
                shown(cwd),
                candidates.join(", ")
            ),
        )
        .hint("forge-workspaces project list --all-workspaces"));
    }
    project_links.pop().ok_or_else(|| {
        Failure::new(
            Word::UnknownProject,
            format!("no Workspace on this machine has a Project {id}."),
        )
        .hint("forge-workspaces project list --all-workspaces")
    })
}

/// The Workspace whose root holds the caller's canonical working directory, if one does.
pub(crate) fn containing<'a>(registered: &'a [Workspace], cwd: &Path) -> Option<&'a Workspace> {
    // Roots never overlap, so at most one contains it; the deepest wins all the same.
    registered
        .iter()
        .filter(|workspace| cwd.starts_with(&workspace.root))
        .max_by_key(|workspace| workspace.root.len())
}

/// Refuses a request from outside every Workspace Root that names no Workspace and needs one.
pub(crate) fn unnamed(cwd: &Path) -> Failure {
    Failure::new(
        Word::NoWorkspace,
        format!(
            "{} is inside no Workspace Root, so the Workspace must be named: give --workspace <workspace-id>.",
            shown(cwd)
        ),
    )
    .hint("forge-workspaces workspace list")
}

fn shown(path: &Path) -> String {
    printable(&path.display().to_string())
}
