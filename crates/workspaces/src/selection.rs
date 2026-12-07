//! The selector rules: which Workspace, and which Project in it, a request means.
//!
//! A Project selector is a bare Slug or a Project Reference `<workspace-id>/<slug>`, and
//! `--workspace <id>` is a global flag. The caller's canonical working directory picks the
//! Workspace Root containing it. Inside a root, only that root's Workspace may be named; outside
//! every root, one must be.
use crate::{
    failure::{Failure, Word},
    ids::{Id, Kind, ProjectReference},
    paths::printable,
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

/// What a command selects, which decides what a refusal tells its caller to give.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Selecting<'a> {
    /// A Workspace only, as `project list` does.
    Workspace,
    /// A Project.
    Project(&'a ProjectSelector),
}

/// Picks the Workspace a request means, from the registered ones, the caller's canonical working
/// directory and `--workspace`.
pub(crate) fn workspace(
    registered: &[Workspace],
    cwd: &Path,
    flag: Option<&Id>,
    selecting: Selecting<'_>,
) -> Result<Workspace, Failure> {
    let referenced = match selecting {
        Selecting::Workspace => None,
        Selecting::Project(selector) => selector.workspace(),
    };
    let named = match (flag, referenced) {
        (Some(flag), Some(referenced)) if flag != referenced => {
            return Err(Failure::new(
                Word::SelectorConflict,
                format!(
                    "--workspace {flag} and the Project Reference {} name different Workspaces.",
                    reference(referenced, selecting)
                ),
            ));
        }
        (Some(flag), _) => Some((flag, format!("--workspace {flag}"))),
        (None, Some(referenced)) => Some((
            referenced,
            format!("the Project Reference {}", reference(referenced, selecting)),
        )),
        (None, None) => None,
    };
    match (containing(registered, cwd), named) {
        (Some(here), Some((named, how))) if here.id != *named => Err(Failure::new(
            Word::OtherWorkspace,
            format!(
                "the current directory is inside {}, the root of Workspace {}, and {how} names Workspace {named}. Inside a Workspace Root only its own Workspace can be selected.",
                printable(&here.root),
                here.id
            ),
        )),
        (Some(here), _) => Ok(here.clone()),
        (None, Some((named, _))) => registered
            .iter()
            .find(|workspace| workspace.id == *named)
            .cloned()
            .ok_or_else(|| {
                Failure::new(
                    Word::UnknownWorkspace,
                    format!("no Workspace {named} is registered on this machine."),
                )
                .hint("forge-workspaces workspace list")
            }),
        (None, None) => Err(outside(cwd, selecting)),
    }
}

/// The Workspace whose root holds the caller's canonical working directory, if one does.
pub(crate) fn containing<'a>(registered: &'a [Workspace], cwd: &Path) -> Option<&'a Workspace> {
    // Roots never overlap, so at most one contains it; the deepest wins all the same.
    registered
        .iter()
        .filter(|workspace| cwd.starts_with(&workspace.root))
        .max_by_key(|workspace| workspace.root.len())
}

/// The Project Reference a selector names in a Workspace; none when no Project is selected.
fn reference(workspace: &Id, selecting: Selecting<'_>) -> String {
    match selecting {
        Selecting::Workspace => String::new(),
        Selecting::Project(selector) => {
            ProjectReference::new(workspace, selector.slug()).to_string()
        }
    }
}

/// Refuses a request from outside every Workspace Root that names no Workspace.
fn outside(cwd: &Path, selecting: Selecting<'_>) -> Failure {
    let cwd = printable(&cwd.display().to_string());
    let failure = match selecting {
        Selecting::Workspace => Failure::new(
            Word::NoWorkspace,
            format!(
                "{cwd} is inside no Workspace Root, so the Workspace must be named: give --workspace <workspace-id>."
            ),
        ),
        Selecting::Project(selector) => Failure::new(
            Word::NoWorkspace,
            format!(
                "{cwd} is inside no Workspace Root, so the Slug {} needs its Workspace: give a Project Reference <workspace-id>/{} or --workspace <workspace-id>.",
                selector.slug(),
                selector.slug()
            ),
        ),
    };
    failure.hint("forge-workspaces workspace list")
}
