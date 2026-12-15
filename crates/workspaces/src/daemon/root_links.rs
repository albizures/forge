//! Checking and making the Root Links of a Workspace Root, from the Root Link List in its Source
//! Repository. A check reads only; a create runs in the mutation lane, so that it never races a
//! worktree create or a move.
use super::{Shared, projects, select};
use crate::{
    failure::{Failure, Word},
    ids::Id,
    paths::printable,
    repositories,
    root_links::{self, Entry, LIST, State},
    store::ProjectLink,
    suggest,
    wire::{
        root_link::{
            CheckRootLinks, CreateRootLinks, Finding, Found, RootLinkReport, RootLinksCreated,
        },
        workspace::Workspace,
    },
};
use std::path::{Path, PathBuf};

pub(super) fn check(shared: &Shared, request: &CheckRootLinks) -> Result<RootLinkReport, Failure> {
    let workspace = select::workspace(shared, &request.scope)?;
    let listed = Listed::read(shared, &workspace)?;
    let findings = listed
        .missing()
        .map(|entry| listed.missing_finding(entry))
        .collect();
    Ok(RootLinkReport {
        workspace: workspace.id,
        findings,
    })
}

pub(super) fn create(
    shared: &Shared,
    request: &CreateRootLinks,
) -> Result<RootLinksCreated, Failure> {
    let _lane = shared.mutation_lane();
    let workspace = select::workspace(shared, &request.scope)?;
    let listed = Listed::read(shared, &workspace)?;
    let missing: Vec<&Entry> = listed.missing().collect();
    let mut made: Vec<String> = Vec::new();
    for (made_so_far, entry) in missing.iter().enumerate() {
        if let Err(error) = root_links::make(&listed.root, &listed.source_relative, entry) {
            let not_made: Vec<String> = missing[made_so_far..]
                .iter()
                .map(|entry| listed.printable_path(&entry.path))
                .collect();
            let made_shown: Vec<String> = made.iter().map(|path| printable(path)).collect();
            return Err(Failure::refused(format!(
                "writing {} failed ({error}). Made: {}. Not made: {}.",
                listed.printable_path(&entry.path),
                listed_or_none(&made_shown),
                not_made.join(", "),
            ))
            .hint(suggest::in_workspace(
                &workspace.id,
                &["root-link", "create"],
            )));
        }
        tracing::info!(workspace = %workspace.id, "root link made");
        made.push(listed.absolute(&entry.path));
    }
    Ok(RootLinksCreated {
        made,
        leftovers: Vec::new(),
    })
}

fn listed_or_none(paths: &[String]) -> String {
    if paths.is_empty() {
        "none".to_owned()
    } else {
        paths.join(", ")
    }
}

/// A Workspace Root with the Root Link List of its Source Repository.
struct Listed {
    root: PathBuf,
    /// The Source Repository, absolute.
    source: PathBuf,
    /// The Source Repository, relative to the root.
    source_relative: PathBuf,
    entries: Vec<Entry>,
}

impl Listed {
    fn read(shared: &Shared, workspace: &Workspace) -> Result<Self, Failure> {
        let project = source_repository(shared, workspace)?;
        let source = projects::repository(&project, "its Root Link List can't be read")?;
        let entries = root_links::read(&source)?;
        Ok(Self {
            root: PathBuf::from(&workspace.root),
            source,
            source_relative: PathBuf::from(&project.repository),
            entries,
        })
    }

    fn missing(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|entry| root_links::inspect(&self.root, &self.source, entry) == State::Missing)
    }

    fn missing_finding(&self, entry: &Entry) -> Finding {
        Finding {
            word: Found::RootLinkMissing,
            path: self.absolute(&entry.path),
            message: format!(
                "nothing is at {}, where the Root Link to {} goes.",
                self.printable_path(&entry.path),
                printable(&self.source.join(&entry.target).to_string_lossy())
            ),
        }
    }

    fn absolute(&self, path: &Path) -> String {
        self.root.join(path).to_string_lossy().into_owned()
    }

    fn printable_path(&self, path: &Path) -> String {
        printable(&self.absolute(path))
    }
}

/// The Project Link whose Repository holds the Root Link List at its top level.
fn source_repository(shared: &Shared, workspace: &Workspace) -> Result<ProjectLink, Failure> {
    let projects = shared.store.projects(workspace)?;
    let (mut holders, others): (Vec<ProjectLink>, Vec<ProjectLink>) =
        projects.into_iter().partition(|project| {
            root_links::holds_list(Path::new(&repositories::absolute(
                &workspace.root,
                &project.repository,
            )))
        });
    match holders.len() {
        1 => Ok(holders.remove(0)),
        0 => {
            let gone: Vec<&Id> = others
                .iter()
                .filter(|project| {
                    projects::present_repository(workspace, &project.repository).is_none()
                })
                .map(|project| &project.id)
                .collect();
            let gone = if gone.is_empty() {
                String::new()
            } else {
                format!(
                    " The Repositories of {} are missing, so they were not looked in.",
                    ids(gone.into_iter())
                )
            };
            Err(Failure::new(
                Word::NoSourceRepository,
                format!(
                    "no Project of Workspace {} has a {LIST} at its Repository's top level, so it has no Source Repository.{gone}",
                    workspace.id
                ),
            )
            .hint(suggest::in_workspace(&workspace.id, &["project", "list"])))
        }
        _ => Err(Failure::new(
            Word::AmbiguousSourceRepository,
            format!(
                "several Projects of Workspace {} have a {LIST} at their Repository's top level: {}. Only one may be its Source Repository.",
                workspace.id,
                ids(holders.iter().map(|project| &project.id))
            ),
        )),
    }
}

fn ids<'a>(ids: impl Iterator<Item = &'a Id>) -> String {
    ids.map(Id::as_str).collect::<Vec<_>>().join(", ")
}
