//! Checking and making the Root Links of a Workspace Root, from the Root Link List in its Source
//! Repository. A check reads only; a create runs in the mutation lane, so that it never races a
//! worktree create or a move.
use super::{Shared, projects, select};
use crate::{
    failure::{Failure, Word},
    ids::Id,
    paths::printable,
    repositories,
    root_links::{self, Entry, InTheWay, LIST, List, NotFolder, Searched, State},
    store::ProjectLink,
    suggest,
    tracked_links::{self, Fault},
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
    Ok(RootLinkReport {
        workspace: workspace.id,
        findings: listed.report(shared),
    })
}

pub(super) fn create(
    shared: &Shared,
    request: &CreateRootLinks,
) -> Result<RootLinksCreated, Failure> {
    let _lane = shared.mutation_lane();
    let workspace = select::workspace(shared, &request.scope)?;
    let listed = Listed::read(shared, &workspace)?;
    let inspected = listed.inspect();
    // Everything is checked before anything is written.
    let blocking = listed.findings(inspected.iter().filter(|(_, state)| state.blocks()));
    if !blocking.is_empty() {
        return Err(blocked(&workspace, &blocking));
    }
    let leftovers = listed.leftovers();
    let missing: Vec<&Entry> = inspected
        .iter()
        .filter(|(_, state)| *state == State::Missing)
        .map(|(entry, _)| *entry)
        .collect();
    let mut made: Vec<String> = Vec::new();
    let mut folders_made: Vec<PathBuf> = Vec::new();
    for (made_so_far, entry) in missing.iter().enumerate() {
        let written = root_links::make(
            &listed.root,
            &listed.source_relative,
            entry,
            &mut folders_made,
        );
        if let Err(error) = written {
            let not_made: Vec<String> = missing[made_so_far..]
                .iter()
                .map(|entry| listed.printable_path(&entry.path))
                .collect();
            let made_shown: Vec<String> = made.iter().map(|path| printable(path)).collect();
            let folders_shown: Vec<String> = folders_made
                .iter()
                .map(|folder| listed.printable_path(folder))
                .collect();
            return Err(Failure::refused(format!(
                "writing {} failed ({error}). Made: {}. Folders made: {}. Not made: {}.",
                listed.printable_path(&entry.path),
                listed_or_none(&made_shown),
                listed_or_none(&folders_shown),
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
    Ok(RootLinksCreated { made, leftovers })
}

/// The refusal of a `create` that something is in the way of, naming every problem.
fn blocked(workspace: &Workspace, blocking: &[Finding]) -> Failure {
    let named: Vec<String> = blocking
        .iter()
        .map(|finding| format!("{}: {}", finding.word.text(), finding.message))
        .collect();
    Failure::new(
        Word::RootLinksBlocked,
        format!(
            "nothing was made, because of {} with the Root Links of Workspace {}: {}",
            match blocking.len() {
                1 => "one problem".to_owned(),
                count => format!("{count} problems"),
            },
            workspace.id,
            named.join(" ")
        ),
    )
    .hint(suggest::in_workspace(
        &workspace.id,
        &["root-link", "check", "--json"],
    ))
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
    list: List,
}

impl Listed {
    fn read(shared: &Shared, workspace: &Workspace) -> Result<Self, Failure> {
        let project = source_repository(shared, workspace)?;
        let source = projects::repository(&project, "its Root Link List can't be read")?;
        let list = root_links::read(&source)?;
        Ok(Self {
            root: PathBuf::from(&workspace.root),
            source,
            source_relative: PathBuf::from(&project.repository),
            list,
        })
    }

    /// What is at each entry's path, in the list's order.
    fn inspect(&self) -> Vec<(&Entry, State)> {
        self.list
            .entries
            .iter()
            .map(|entry| (entry, root_links::inspect(&self.root, &self.source, entry)))
            .collect()
    }

    /// Every finding of `check`, by path: one for each entry that isn't correct, the Leftovers,
    /// and the tracked links that won't work in another clone.
    fn report(&self, shared: &Shared) -> Vec<Finding> {
        let mut findings = self.findings(&self.inspect());
        for leftover in self.leftovers() {
            // A folder that can't be entered is already named, as a parent of an entry.
            let named = findings
                .iter()
                .any(|seen| seen.word == leftover.word && seen.path == leftover.path);
            if !named {
                findings.push(leftover);
            }
        }
        findings.extend(self.tracked_links(shared));
        findings.sort_by(|a, b| a.path.cmp(&b.path));
        findings
    }

    /// A finding for each entry that isn't correct, without repeating one about a parent that
    /// several entries share.
    fn findings<'a>(
        &self,
        inspected: impl IntoIterator<Item = &'a (&'a Entry, State)>,
    ) -> Vec<Finding> {
        let mut findings: Vec<Finding> = Vec::new();
        for (entry, state) in inspected {
            let Some(finding) = self.finding(entry, state) else {
                continue;
            };
            let repeated = findings
                .iter()
                .any(|seen| seen.word == finding.word && seen.path == finding.path);
            if !repeated {
                findings.push(finding);
            }
        }
        findings
    }

    fn finding(&self, entry: &Entry, state: &State) -> Option<Finding> {
        let at = self.printable_path(&entry.path);
        let goes = format!(
            "where the Root Link to {} goes",
            printable(&self.source.join(&entry.target).to_string_lossy())
        );
        let (word, path, message) = match state {
            State::Correct => return None,
            State::Missing => (
                Found::RootLinkMissing,
                &entry.path,
                format!("nothing is at {at}, {goes}."),
            ),
            State::InTheWay(what) => {
                let what = match what {
                    InTheWay::File => "a real file".to_owned(),
                    InTheWay::Folder => "a real folder".to_owned(),
                    InTheWay::Link(destination) => {
                        format!("a link to {}", printable(&destination.to_string_lossy()))
                    }
                };
                (
                    Found::InTheWay,
                    &entry.path,
                    format!("{what} is at {at}, {goes}. It is kept."),
                )
            }
            State::ParentNotFolder { parent, is } => {
                let is = match is {
                    NotFolder::Link => "a link",
                    NotFolder::File => "a file",
                };
                (
                    Found::ParentNotFolder,
                    parent,
                    format!(
                        "{} is {is}, not a real folder, so no Root Link can be made in it.",
                        self.printable_path(parent)
                    ),
                )
            }
            State::CannotInspect { path, error } => (
                Found::CannotInspect,
                path,
                format!(
                    "{} can't be looked at ({}), so the Root Links at or below it can't be checked.",
                    self.printable_path(path),
                    printable(error)
                ),
            ),
        };
        Some(Finding {
            word,
            path: self.absolute(path),
            message,
        })
    }

    /// A finding for each Leftover, and a `cannot-inspect` for each folder that couldn't be
    /// searched for them, by path. Neither blocks `create`.
    fn leftovers(&self) -> Vec<Finding> {
        root_links::leftovers(&self.root, &self.source, &self.list)
            .into_iter()
            .map(|unlisted| match unlisted {
                Searched::Leftover { path, destination } => Finding {
                    word: Found::Leftover,
                    message: format!(
                        "{} leads to {}, in the Source Repository, but the Root Link List doesn't name it. It is kept: delete it if it isn't needed.",
                        self.printable_path(&path),
                        printable(&destination.to_string_lossy())
                    ),
                    path: self.absolute(&path),
                },
                Searched::CannotSearch { folder, error } => Finding {
                    word: Found::CannotInspect,
                    message: format!(
                        "{} can't be searched for Leftovers ({}).",
                        self.printable_path(&folder),
                        printable(&error)
                    ),
                    path: self.absolute(&folder),
                },
            })
            .collect()
    }

    /// A finding for each link git tracks in the Source Repository that won't work in another
    /// clone of it, or a `cannot-inspect` about the Repository when git can't list them. Only
    /// `check` looks at them.
    fn tracked_links(&self, shared: &Shared) -> Vec<Finding> {
        let shown_source = shown(&self.source);
        let about_source = |message: String| Finding {
            word: Found::CannotInspect,
            path: full(&self.source),
            message,
        };
        let real_source = match std::fs::canonicalize(&self.source) {
            Ok(real) => real,
            Err(error) => {
                return vec![about_source(format!(
                    "{shown_source} can't be resolved ({}), so the links git tracks in it weren't checked.",
                    printable(&error.to_string())
                ))];
            }
        };
        let tracked = match tracked_links::tracked(&shared.git, &self.source) {
            Ok(tracked) => tracked,
            Err(error) => {
                return vec![about_source(format!(
                    "the links git tracks in {shown_source} can't be listed ({}), so they weren't checked.",
                    printable(&error)
                ))];
            }
        };
        tracked
            .iter()
            .filter_map(|link| {
                let fault = tracked_links::follow(&real_source, link)?;
                let path = self.source.join(link);
                let shown = shown(&path);
                let (word, message) = match fault {
                    Fault::Outside => (
                        Found::TrackedLinkOutside,
                        format!(
                            "{shown}, a link git tracks, leads outside {shown_source}, so it won't work in another clone of it."
                        ),
                    ),
                    Fault::Absolute => (
                        Found::TrackedLinkAbsolute,
                        format!(
                            "{shown}, a link git tracks, is absolute or goes through an absolute link, so it works only where {shown_source} is now."
                        ),
                    ),
                    Fault::Broken => (
                        Found::TrackedLinkBroken,
                        format!("{shown}, a link git tracks, leads to nothing."),
                    ),
                    Fault::CannotFollow(error) => (
                        Found::CannotInspect,
                        format!(
                            "{shown}, a link git tracks, can't be followed ({}).",
                            printable(&error)
                        ),
                    ),
                };
                Some(Finding {
                    word,
                    path: full(&path),
                    message,
                })
            })
            .collect()
    }

    /// A path relative to the root, made absolute.
    fn absolute(&self, path: &Path) -> String {
        full(&self.root.join(path))
    }

    /// A path relative to the root, made absolute and safe to print.
    fn printable_path(&self, path: &Path) -> String {
        shown(&self.root.join(path))
    }
}

/// An absolute path as a finding gives it.
fn full(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// An absolute path as a message shows it.
fn shown(path: &Path) -> String {
    printable(&full(path))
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
