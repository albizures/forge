//! Checking and making the Root Links of a Workspace Root, from the Root Link List in its Source
//! Repository. A check reads only; a create runs in the mutation lane, so that it never races a
//! worktree create or a move.
use super::{Shared, projects, select};
use crate::{
    failure::{Failure, Word},
    git::Git,
    ids::Id,
    layout,
    paths::printable,
    repositories,
    root_links::{
        self, Entry, Fenced, InTheWay, LIST, List, NotFolder, Searched, State, Unfollowed, Unusable,
    },
    store::ProjectLink,
    suggest,
    tracked_links::{self, Fault, FaultyLink},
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
        findings: listed.report(&shared.git),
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
    let mut blocking = listed.unusable();
    blocking.extend(listed.findings(inspected.iter().filter(|(_, state)| state.blocks())));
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
    /// The Source Repository's real path, found once, or why it couldn't be.
    real_source: Result<PathBuf, String>,
    /// The Source Repository, relative to the root.
    source_relative: PathBuf,
    list: List,
}

impl Listed {
    fn read(shared: &Shared, workspace: &Workspace) -> Result<Self, Failure> {
        let (project, others) = source_and_other_projects(shared, workspace)?;
        let source = projects::repository(&project, "its Root Link List can't be read")?;
        let mut fenced = vec![
            Fenced::new(&project.repository, "the Source Repository".to_owned()),
            Fenced::new(layout::WORKTREE_ROOT, "the Worktree Root".to_owned()),
        ];
        fenced.extend(others.iter().map(|other| {
            Fenced::new(
                &other.repository,
                format!("the Repository of the Project {}", other.id),
            )
        }));
        let real_source = std::fs::canonicalize(&source).map_err(|error| error.to_string());
        let list = root_links::read(&source, &real_source, &fenced)?;
        Ok(Self {
            root: PathBuf::from(&workspace.root),
            source,
            real_source,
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
    /// and the Tracked Links that won't work in another clone.
    fn report(&self, git: &Git) -> Vec<Finding> {
        let mut findings = self.unusable();
        findings.extend(self.findings(&self.inspect()));
        match &self.real_source {
            Ok(real_source) => {
                // A folder that can't be entered is already named, as a parent of an entry.
                for leftover in self.leftovers_in(real_source) {
                    push_new(&mut findings, leftover);
                }
                findings.extend(tracked_link_findings(git, &self.source, real_source));
            }
            Err(error) => findings.push(self.unresolved(error, "Leftovers and Tracked Links")),
        }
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
            if let Some(finding) = self.finding(entry, state) {
                push_new(&mut findings, finding);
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

    /// For each entry that can't be made, an `invalid-entry` when it never can, about its root
    /// path, or about the Root Link List when that path can't be used; and a `cannot-inspect`
    /// about its target when that couldn't be followed.
    fn unusable(&self) -> Vec<Finding> {
        let list = self.source.join(LIST);
        let mut findings = Vec::new();
        for Unusable {
            written_path,
            written_target,
            path,
            reasons,
            unfollowed,
        } in &self.list.unusable
        {
            if !reasons.is_empty() {
                findings.push(Finding {
                    word: Found::InvalidEntry,
                    path: match path {
                        Some(path) => self.absolute(path),
                        None => for_finding(&list),
                    },
                    message: format!(
                        "the entry \"{}\": \"{}\" in {} can never be made: {}.",
                        printable(written_path),
                        printable(written_target),
                        for_message(&list),
                        reasons.join("; ")
                    ),
                });
            }
            if let Some(Unfollowed { target, error }) = unfollowed {
                let target = self.source.join(target);
                findings.push(Finding {
                    word: Found::CannotInspect,
                    message: format!(
                        "{}, the target of the entry \"{}\" in {}, can't be followed ({}), so whether it can be linked to is unknown.",
                        for_message(&target),
                        printable(written_path),
                        for_message(&list),
                        printable(error)
                    ),
                    path: for_finding(&target),
                });
            }
        }
        findings
    }

    /// A finding for each Leftover, and a `cannot-inspect` for each folder that couldn't be
    /// searched for them and each unlisted link that couldn't be followed, by path; or one
    /// `cannot-inspect` about the Source Repository when its real path couldn't be found. None
    /// blocks `create`, though in that last case every entry's target does, so `create` gets
    /// here only with a list of no entries.
    fn leftovers(&self) -> Vec<Finding> {
        match &self.real_source {
            Ok(real_source) => self.leftovers_in(real_source),
            Err(error) => vec![self.unresolved(error, "Leftovers")],
        }
    }

    fn leftovers_in(&self, real_source: &Path) -> Vec<Finding> {
        root_links::leftovers(&self.root, real_source, &self.list)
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
                Searched::CannotFollow { path, error } => Finding {
                    word: Found::CannotInspect,
                    message: format!(
                        "{} can't be followed ({}), so whether it is a Leftover is unknown. It is kept.",
                        self.printable_path(&path),
                        printable(&error)
                    ),
                    path: self.absolute(&path),
                },
            })
            .collect()
    }

    /// The `cannot-inspect` about the Source Repository when its real path couldn't be found, so
    /// that what is named wasn't checked.
    fn unresolved(&self, error: &str, unchecked: &str) -> Finding {
        Finding {
            word: Found::CannotInspect,
            message: format!(
                "{} can't be resolved ({}), so its {unchecked} weren't checked.",
                for_message(&self.source),
                printable(error)
            ),
            path: for_finding(&self.source),
        }
    }

    /// A path relative to the root, made absolute.
    fn absolute(&self, path: &Path) -> String {
        for_finding(&self.root.join(path))
    }

    /// A path relative to the root, made absolute and safe to print.
    fn printable_path(&self, path: &Path) -> String {
        for_message(&self.root.join(path))
    }
}

/// Adds a finding unless one with its word and path is already there.
fn push_new(findings: &mut Vec<Finding>, finding: Finding) {
    if !findings
        .iter()
        .any(|seen| seen.word == finding.word && seen.path == finding.path)
    {
        findings.push(finding);
    }
}

/// An absolute path as a finding's `path` gives it, unescaped.
fn for_finding(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// An absolute path as a message shows it, escaped to be printed safely.
fn for_message(path: &Path) -> String {
    printable(&for_finding(path))
}

/// Which Project Links of a Workspace hold a Root Link List at their Repository's top level: the
/// one rule that finds its Source Repository.
pub(super) enum SourceSearch {
    /// Exactly one does: the Source Repository's Project, with the Workspace's other Project Links.
    Unique {
        source: ProjectLink,
        others: Vec<ProjectLink>,
    },
    /// None does: the Workspace has no Source Repository.
    Absent { projects: Vec<ProjectLink> },
    /// Several do, so none of them is the Source Repository.
    Ambiguous { holders: Vec<ProjectLink> },
}

impl SourceSearch {
    pub(super) fn find(shared: &Shared, workspace: &Workspace) -> Result<Self, Failure> {
        let projects = shared.store.projects(workspace)?;
        let (mut holders, others): (Vec<ProjectLink>, Vec<ProjectLink>) =
            projects.into_iter().partition(|project| {
                root_links::holds_list(Path::new(&repositories::absolute(
                    &workspace.root,
                    &project.repository,
                )))
            });
        Ok(match holders.len() {
            1 => Self::Unique {
                source: holders.remove(0),
                others,
            },
            0 => Self::Absent { projects: others },
            _ => Self::Ambiguous { holders },
        })
    }

    /// The Source Repository's Project Link, if there is exactly one.
    pub(super) fn project(self) -> Option<ProjectLink> {
        match self {
            Self::Unique { source, .. } => Some(source),
            Self::Absent { .. } | Self::Ambiguous { .. } => None,
        }
    }
}

/// The Source Repository's Project Link, with the Workspace's other Project Links, or the failure
/// that says why there is none.
fn source_and_other_projects(
    shared: &Shared,
    workspace: &Workspace,
) -> Result<(ProjectLink, Vec<ProjectLink>), Failure> {
    match SourceSearch::find(shared, workspace)? {
        SourceSearch::Unique { source, others } => Ok((source, others)),
        SourceSearch::Absent { projects } => {
            let gone: Vec<&Id> = projects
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
        SourceSearch::Ambiguous { holders } => Err(Failure::new(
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

/// A finding for each Tracked Link of the Source Repository that won't work in another
/// clone of it, or a `cannot-inspect` about the Repository when git can't list them. Only
/// `check` looks at them.
fn tracked_link_findings(git: &Git, source: &Path, real_source: &Path) -> Vec<Finding> {
    let shown_source = for_message(source);
    let faulty = match tracked_links::check(git, source, real_source) {
        Ok(faulty) => faulty,
        Err(error) => {
            return vec![Finding {
                word: Found::CannotInspect,
                path: for_finding(source),
                message: format!(
                    "the Tracked Links of {shown_source} can't be listed ({}), so they weren't checked.",
                    printable(&error)
                ),
            }];
        }
    };
    faulty
        .into_iter()
        .map(|FaultyLink { link, fault }| {
            let path = source.join(link);
            let shown_link = for_message(&path);
            let (word, message) = match fault {
                Fault::Outside => (
                    Found::TrackedLinkOutside,
                    format!(
                        "{shown_link}, a Tracked Link, leads outside {shown_source}, so it won't work in another clone of it."
                    ),
                ),
                Fault::Absolute => (
                    Found::TrackedLinkAbsolute,
                    format!(
                        "{shown_link}, a Tracked Link, is absolute or goes through an absolute link, so it works only where {shown_source} is now."
                    ),
                ),
                Fault::Broken => (
                    Found::TrackedLinkBroken,
                    format!(
                        "{shown_link}, a Tracked Link, leads to nothing, or round a loop of links."
                    ),
                ),
                Fault::CannotFollow(error) => (
                    Found::CannotInspect,
                    format!(
                        "{shown_link}, a Tracked Link, can't be followed ({}).",
                        printable(&error)
                    ),
                ),
            };
            Finding {
                word,
                path: for_finding(&path),
                message,
            }
        })
        .collect()
}
