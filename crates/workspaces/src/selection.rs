//! The selector rules: which Workspace, and which Project in it, a request means.
//!
//! A Project selector is a bare Slug or a Project Reference `<workspace-id>/<slug>`, and
//! `--workspace <id>` is a global flag. The caller's canonical working directory picks the
//! Workspace Root containing it. Inside a root, only that root's Workspace may be named. Outside
//! every root, a Project that only one Workspace has is enough; otherwise a Workspace must be named.
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind, ProjectReference},
    paths::printable,
    store::Registration,
    wire::workspace::Workspace,
};
use std::path::Path;

/// A bare Slug or a Project Reference, as a caller selects a Project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ProjectSelector {
    Slug(Id),
    Reference { workspace: Id, slug: Id },
}

impl ProjectSelector {
    pub(crate) fn parse(text: &str) -> Result<Self, Failure> {
        let Some((workspace, slug)) = text.split_once('/') else {
            return Ok(Self::Slug(Id::parse(Kind::Slug, text)?));
        };
        let part = |kind, part| {
            Id::parse(kind, part).map_err(|failure| {
                Failure::new(
                    failure.word,
                    format!(
                        "{:?} is no Project Reference <workspace-id>/<slug>: {}",
                        printable(text),
                        failure.message
                    ),
                )
            })
        };
        Ok(Self::Reference {
            workspace: part(Kind::Workspace, workspace)?,
            slug: part(Kind::Slug, slug)?,
        })
    }

    pub(crate) fn slug(&self) -> &Id {
        match self {
            Self::Slug(slug) | Self::Reference { slug, .. } => slug,
        }
    }

    /// The Workspace it names, if it names one.
    fn workspace(&self) -> Option<&Id> {
        match self {
            Self::Slug(_) => None,
            Self::Reference { workspace, .. } => Some(workspace),
        }
    }
}

/// A Workspace as a request names it, and how, for the refusals.
#[derive(Debug)]
pub(crate) struct Named {
    id: Id,
    how: String,
}

/// The Workspace that `--workspace` or a Project Reference names, if either does.
pub(crate) fn named(
    flag: Option<Id>,
    selector: Option<&ProjectSelector>,
) -> Result<Option<Named>, Failure> {
    let referenced = selector.and_then(|selector| Some((selector.workspace()?, selector.slug())));
    match (flag, referenced) {
        (Some(flag), Some((workspace, slug))) if flag != *workspace => Err(Failure::new(
            Word::SelectorConflict,
            format!(
                "--workspace {flag} and the Project Reference {} name different Workspaces.",
                ProjectReference::new(workspace, slug)
            ),
        )),
        (Some(flag), _) => Ok(Some(Named {
            how: format!("--workspace {flag}"),
            id: flag,
        })),
        (None, Some((workspace, slug))) => Ok(Some(Named {
            id: workspace.clone(),
            how: format!(
                "the Project Reference {}",
                ProjectReference::new(workspace, slug)
            ),
        })),
        (None, None) => Ok(None),
    }
}

/// Picks the Workspace a request means, from the registered ones, the caller's canonical working
/// directory and the Workspace it names. None outside every Workspace Root when it names none:
/// then a Project's links may decide, else it is [`unnamed`].
pub(crate) fn workspace(
    registered: &[Workspace],
    cwd: &Path,
    named: Option<&Named>,
) -> Result<Option<Workspace>, Failure> {
    match (containing(registered, cwd), named) {
        (Some(here), Some(Named { id, how })) if here.id != *id => Err(Failure::new(
            Word::OtherWorkspace,
            format!(
                "the current directory is inside {}, the root of Workspace {}, and {how} names Workspace {id}. Inside a Workspace Root only its own Workspace can be selected.",
                printable(&here.root),
                here.id
            ),
        )),
        (Some(here), _) => Ok(Some(here.clone())),
        (None, Some(Named { id, .. })) => registered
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

/// Picks the Project a Slug means outside every Workspace Root when no Workspace is named, from
/// every registration of that Slug on this machine: the only one there is.
pub(crate) fn only(
    cwd: &Path,
    slug: &Id,
    mut registrations: Vec<Registration>,
) -> Result<Registration, Failure> {
    if registrations.len() > 1 {
        let candidates: Vec<&str> = registrations
            .iter()
            .map(|project| project.workspace.id.as_str())
            .collect();
        return Err(Failure::new(
            Word::AmbiguousWorkspace,
            format!(
                "{} is inside no Workspace Root, and several Workspaces have the Project {slug}: {}. Choose one with --workspace <workspace-id>.",
                shown(cwd),
                candidates.join(", ")
            ),
        )
        .hint("forge-workspaces workspace list"));
    }
    registrations.pop().ok_or_else(|| {
        Failure::new(
            Word::UnknownProject,
            format!("no Workspace on this machine has a Project {slug}."),
        )
        .hint("forge-workspaces workspace list")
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
