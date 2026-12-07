//! `worktree doctor`: drift between the store, the Worktree Root and git, found by reading only.
//! It takes no mutation lane and writes nothing: no file, no git metadata, no row. git is asked
//! only what cannot refresh an index.
use super::{
    Shared, select,
    worktrees::{present_repository, reference},
};
use crate::{
    failure::Failure,
    ids::{Id, Kind},
    layout::{self, Ignore},
    linked,
    paths::printable,
    safety,
    store::{Registration, Stored},
    wire::{
        doctor::{Doctor, DoctorReport, Drift, Finding},
        workspace::Workspace,
        worktree::{Fact, State},
    },
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn doctor(shared: &Shared, request: &Doctor) -> Result<DoctorReport, Failure> {
    let (workspace, projects, only) = if let Some(selector) = &request.project {
        let project = select::project(shared, &request.scope, selector)?;
        (project.workspace.clone(), vec![project], true)
    } else {
        let workspace = select::workspace(shared, &request.scope)?;
        let projects = shared.store.projects(&workspace)?;
        (workspace, projects, false)
    };
    let slug = projects
        .first()
        .filter(|_| only)
        .map(|project| &project.slug);
    let worktrees = shared.store.worktrees(&workspace, slug)?;
    let mut findings = Vec::new();
    if !only {
        worktree_root(shared, &workspace, &projects, &worktrees, &mut findings);
    }
    for project in &projects {
        let rows: Vec<&Stored> = worktrees
            .iter()
            .filter(|stored| stored.slug == project.slug)
            .collect();
        Examined {
            shared,
            project,
            reference: reference(&project.workspace, &project.slug),
            repository: present_repository(&project.workspace, &project.repository),
            rows: &rows,
        }
        .examine(&mut findings)?;
    }
    Ok(DoctorReport {
        workspace: workspace.id,
        findings,
    })
}

/// The Worktree Root itself: whether it is a directory, its `.gitignore`, and folders in it that
/// belong to no Project.
fn worktree_root(
    shared: &Shared,
    workspace: &Workspace,
    projects: &[Registration],
    worktrees: &[Stored],
    findings: &mut Vec<Finding>,
) {
    let root = Path::new(&workspace.root);
    let path = layout::worktree_root(root);
    let workspace_flag = format!("--workspace {}", workspace.id);
    match fs::symlink_metadata(&path) {
        // Nothing was made yet, so nothing drifted.
        Err(_) => return,
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            findings.push(Finding {
                word: Drift::PlacementInvalid,
                project: None,
                worktree: None,
                path: Some(shown(&path)),
                message: format!(
                    "the Worktree Root {} is a symbolic link or no directory, so no Managed Worktree can be made, kept or removed under it. Put a directory there.",
                    shown(&path)
                ),
                suggestion: format!("forge-workspaces worktree list {workspace_flag}"),
            });
            return;
        }
    }
    let (gitignore, ignore) = layout::ignore_file(root);
    let word = match ignore {
        Ignore::Intact => None,
        Ignore::Missing => Some(Drift::GitignoreMissing),
        Ignore::Altered => Some(Drift::GitignoreAltered),
    };
    if let Some(word) = word {
        let (suggestion, rerun) = rewrites_gitignore(shared, workspace, worktrees);
        let what = if word == Drift::GitignoreMissing {
            "is missing".to_owned()
        } else {
            format!("no longer holds just {:?}", layout::IGNORE_RULE)
        };
        let fix = if word == Drift::GitignoreMissing {
            rerun
        } else {
            format!("Delete it; then {rerun}")
        };
        findings.push(Finding {
            word,
            project: None,
            worktree: None,
            path: Some(shown(&gitignore)),
            message: format!(
                "{} {what}, so an enclosing repository may show the Managed Worktrees. {fix}",
                shown(&gitignore)
            ),
            suggestion,
        });
    }
    let slugs: BTreeSet<&str> = projects
        .iter()
        .map(|project| project.slug.as_str())
        .collect();
    for (name, folder) in directories(&path) {
        if slugs.contains(name.as_str()) {
            continue;
        }
        findings.push(Finding {
            word: Drift::UnknownDirectory,
            project: None,
            worktree: None,
            path: Some(shown(&folder)),
            message: format!(
                "{} is in the Worktree Root, and no Project of the Workspace has the Slug {}. Register the Project whose worktrees it holds, or move it out.",
                shown(&folder),
                printable(&name)
            ),
            suggestion: format!("forge-workspaces project list {workspace_flag}"),
        });
    }
}

/// A command that writes a missing `.gitignore` back and changes nothing else: a rerun of
/// `create` for a `ready` Managed Worktree on the branch it has. Also what to tell the Operator.
fn rewrites_gitignore(
    shared: &Shared,
    workspace: &Workspace,
    worktrees: &[Stored],
) -> (String, String) {
    let root = Path::new(&workspace.root);
    let rerun = worktrees
        .iter()
        .filter(|stored| stored.state == State::Ready)
        .find_map(|stored| {
            let path = layout::worktree_path(root, &stored.slug, &stored.id);
            let branch = linked::branch(&shared.git, &path)?;
            Some(format!(
                "forge-workspaces worktree create {} {} --branch {}",
                reference(workspace, &stored.slug),
                stored.id,
                quote(&branch)
            ))
        });
    match rerun {
        Some(command) => (
            command,
            "rerunning create for a ready Managed Worktree writes it again, and changes nothing else."
                .to_owned(),
        ),
        None => (
            "forge-workspaces worktree create <project> <worktree-id> --branch <branch>".to_owned(),
            "the next create writes it again.".to_owned(),
        ),
    }
}

/// One Project, its Repository if present, and its Managed Worktrees.
struct Examined<'a> {
    shared: &'a Shared,
    project: &'a Registration,
    reference: String,
    repository: Option<PathBuf>,
    rows: &'a [&'a Stored],
}

impl Examined<'_> {
    fn examine(&self, findings: &mut Vec<Finding>) -> Result<(), Failure> {
        if self.repository.is_none() {
            findings.push(self.repository_missing());
        }
        for stored in self.rows {
            self.worktree(stored, findings);
        }
        let unknown = self.unknown_directories();
        let reported: BTreeSet<String> = unknown
            .iter()
            .filter_map(|finding| finding.path.clone())
            .collect();
        findings.extend(unknown);
        if let Some(repository) = &self.repository {
            self.unknown_registrations(repository, &reported, findings)?;
        }
        Ok(())
    }

    fn root(&self) -> &Path {
        Path::new(&self.project.workspace.root)
    }

    fn finding(&self, word: Drift, worktree: Option<&Id>, path: &Path) -> Finding {
        Finding {
            word,
            project: Some(self.reference.clone()),
            worktree: worktree.cloned(),
            path: Some(shown(path)),
            message: String::new(),
            suggestion: String::new(),
        }
    }

    fn repository_missing(&self) -> Finding {
        let path = PathBuf::from(crate::repositories::absolute(
            &self.project.workspace.root,
            &self.project.repository,
        ));
        let reference = &self.reference;
        let (message, suggestion) = if self.rows.is_empty() {
            (
                "Put the Repository back there, or remove the Project (its Repository is left as it is) and add it again at its new path.",
                format!("forge-workspaces project remove {reference}"),
            )
        } else {
            (
                "Put the Repository back there: the Project cannot be moved or removed while it has Managed Worktrees.",
                format!("forge-workspaces worktree list --project {reference}"),
            )
        };
        Finding {
            message: format!(
                "the Repository of the Project {reference} is missing from {}. {message}",
                shown(&path)
            ),
            suggestion,
            ..self.finding(Drift::RepositoryMissing, None, &path)
        }
    }

    /// A Managed Worktree that is not `ready`, and a checkout git should have made that is
    /// missing, redirected or no linked worktree of the Repository.
    fn worktree(&self, stored: &Stored, findings: &mut Vec<Finding>) {
        let (reference, id) = (&self.reference, &stored.id);
        let path = layout::worktree_path(self.root(), &self.project.slug, id);
        let repository = self.repository.as_deref();
        let checkout = safety::checkout(
            &self.shared.git,
            self.root(),
            &self.project.slug,
            id,
            repository,
        );
        if stored.state != State::Ready {
            findings.push(self.not_ready(stored, &path, &checkout));
        }
        // Before git made it, nothing need be there.
        if !matches!(stored.state, State::Ready | State::HookPending) {
            return;
        }
        let (word, message, suggestion) = match checkout {
            Ok(_) => return,
            Err(Fact::PlacementInvalid) => (
                Drift::PlacementInvalid,
                format!(
                    "the layout of the Managed Worktree {reference} {id} is redirected by a symbolic link, or something on its path is no directory. Put the folder back at its fixed path, or forget the Managed Worktree: with --force, remove deletes only its registration and touches nothing on disk."
                ),
                format!("forge-workspaces worktree remove {reference} {id} --force"),
            ),
            Err(Fact::CheckoutMissing) => (
                Drift::CheckoutMissing,
                format!(
                    "nothing is at the fixed path of the Managed Worktree {reference} {id}. Removing it forgets it and keeps its branch."
                ),
                format!("forge-workspaces worktree remove {reference} {id}"),
            ),
            // Its Repository missing is reported once, for its Project.
            Err(_) => {
                let Some(repository) = repository else {
                    return;
                };
                (
                    Drift::GitMetadataInvalid,
                    format!(
                        "what is at the fixed path of the Managed Worktree {reference} {id} is no linked worktree of its Project's Repository. If it was moved, git can repair the links; else remove --force deletes the folder."
                    ),
                    format!(
                        "git -C {} worktree repair {}",
                        quote(&shown(repository)),
                        quote(&shown(&path))
                    ),
                )
            }
        };
        findings.push(Finding {
            message,
            suggestion,
            ..self.finding(word, Some(id), &path)
        });
    }

    fn not_ready(&self, stored: &Stored, path: &Path, checkout: &Result<PathBuf, Fact>) -> Finding {
        let (reference, id) = (&self.reference, &stored.id);
        let why = match stored.state {
            State::HookPending => "its Project's Setup Hook has not succeeded in it yet",
            State::Creating => "its create did not finish, or is running now",
            _ => "a step of its create failed",
        };
        let branch = match (&self.repository, checkout) {
            (Some(_), Ok(path)) => linked::branch(&self.shared.git, path),
            _ => None,
        };
        let (fix, suggestion) = match (branch, checkout) {
            (Some(branch), _) => (
                if stored.state == State::HookPending {
                    "Rerunning create on its branch runs the hook again."
                } else {
                    "Rerunning create on its branch repairs it."
                },
                format!(
                    "forge-workspaces worktree create {reference} {id} --branch {}",
                    quote(&branch)
                ),
            ),
            (None, Err(Fact::CheckoutMissing)) => (
                "Nothing is at its fixed path: rerun the create that made it with its --branch and --base, or remove it.",
                format!("forge-workspaces worktree remove {reference} {id}"),
            ),
            (None, Err(_)) if self.repository.is_some() => (
                "What is at its fixed path is no worktree of its Repository: rerun the create that made it with its --branch and --base, which deletes it, or remove it with --force, which deletes it too.",
                format!("forge-workspaces worktree remove {reference} {id} --force"),
            ),
            _ => (
                "Its branch cannot be read: check out a branch in it, or put its Repository back, then rerun create.",
                format!("forge-workspaces worktree info {reference} {id}"),
            ),
        };
        Finding {
            message: format!(
                "the Managed Worktree {reference} {id} is {}: {why}. {fix}",
                stored.state.text()
            ),
            suggestion,
            ..self.finding(Drift::WorktreeNotReady, Some(id), path)
        }
    }

    /// Folders in the Project's Slug folder that are no Managed Worktree of the store.
    fn unknown_directories(&self) -> Vec<Finding> {
        let folder = layout::worktree_root(self.root()).join(self.project.slug.as_str());
        // A redirected one is reported for each Managed Worktree it redirects.
        if !fs::symlink_metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
            return Vec::new();
        }
        let known: BTreeSet<&str> = self.rows.iter().map(|stored| stored.id.as_str()).collect();
        let reference = &self.reference;
        directories(&folder)
            .into_iter()
            .filter(|(name, _)| !known.contains(name.as_str()))
            .map(|(name, path)| {
                let (message, suggestion) = match Id::parse(Kind::Worktree, &name) {
                    Ok(id) => (
                        format!(
                            "{} is at the fixed path of a Managed Worktree {id} of the Project {reference}, which the store does not have. If it is a linked worktree of the Project's Repository, recover adopts it.",
                            shown(&path)
                        ),
                        format!("forge-workspaces worktree recover {reference} {id}"),
                    ),
                    Err(_) => (
                        format!(
                            "{} is in the Slug folder of the Project {reference}, and its name is no Worktree Id. Move it out.",
                            shown(&path)
                        ),
                        format!("forge-workspaces worktree list --project {reference}"),
                    ),
                };
                Finding {
                    message,
                    suggestion,
                    ..self.finding(Drift::UnknownDirectory, None, &path)
                }
            })
            .collect()
    }

    /// Worktrees the Repository's git has registered in the Worktree Root that are no Managed
    /// Worktree of this Project, except at a folder already reported.
    fn unknown_registrations(
        &self,
        repository: &Path,
        reported: &BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) -> Result<(), Failure> {
        let worktree_root = layout::worktree_root(self.root());
        let mut registered = linked::registrations(&self.shared.git, repository)?;
        registered.sort_by(|a, b| a.path.cmp(&b.path));
        let reference = &self.reference;
        let git = |args: String| format!("git -C {} worktree {args}", quote(&shown(repository)));
        for registration in registered {
            let path = Path::new(&registration.path);
            if !path.starts_with(&worktree_root) || reported.contains(&registration.path) {
                continue;
            }
            // At the fixed path of one of this Project's Managed Worktrees, as git has it.
            let fixed = layout::locate(self.root(), path).filter(|(slug, id)| {
                *slug == self.project.slug && layout::worktree_path(self.root(), slug, id) == path
            });
            if let Some((_, id)) = &fixed
                && self.rows.iter().any(|stored| stored.id == *id)
            {
                continue;
            }
            let quoted = quote(&registration.path);
            let exists = fs::symlink_metadata(path).is_ok();
            let (fix, suggestion) = if registration.locked {
                (
                    "git has it locked: unlock it before anything else.".to_owned(),
                    git(format!("unlock {quoted}")),
                )
            } else if !exists {
                (
                    "Its folder is gone: git can drop its registration.".to_owned(),
                    git(format!("remove --force {quoted}")),
                )
            } else if let Some((_, id)) = fixed {
                (
                    "It is at a Managed Worktree's fixed path: recover adopts it.".to_owned(),
                    format!("forge-workspaces worktree recover {reference} {id}"),
                )
            } else {
                (
                    "It is at no fixed path of this Project: git can remove it, refusing if it holds changes.".to_owned(),
                    git(format!("remove {quoted}")),
                )
            };
            findings.push(Finding {
                message: format!(
                    "the Repository of the Project {reference} has a worktree registered at {}, in the Worktree Root, which is no Managed Worktree of the Project. {fix}",
                    printable(&registration.path)
                ),
                suggestion,
                ..self.finding(Drift::UnknownGitWorktree, None, path)
            });
        }
        Ok(())
    }
}

/// The directories in a directory, by name, never through a link. A name that is not UTF-8 is
/// shown lossily.
fn directories(directory: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .collect();
    found.sort();
    found
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A word as a shell reads it back: as it is when it holds nothing the shell would act on, else
/// in single quotes.
fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+:@,=%".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}
