//! Registered Projects, as their Project Links. The column `slug` holds the Project Id.
use super::{Abort, Store, is_unique_violation, workspaces, worktrees};
use crate::{
    failure::{Failure, Word},
    ids::Id,
    layout::WorktreeKey,
    paths::printable,
    suggest,
    wire::workspace::Workspace,
};
use rusqlite::{OptionalExtension, Transaction};

/// A Project Link: a Project's place in one Workspace, as it is stored.
#[derive(Clone, Debug)]
pub(crate) struct ProjectLink {
    pub(crate) workspace: Workspace,
    /// The Project Id.
    pub(crate) id: Id,
    /// Relative to the Workspace Root; `.` for the root itself.
    pub(crate) repository: String,
    pub(crate) setup_hook: Option<String>,
}

impl ProjectLink {
    /// The key of this Project's Managed Worktree with a Worktree Id.
    pub(crate) fn worktree(&self, id: Id) -> WorktreeKey {
        WorktreeKey {
            workspace: self.workspace.clone(),
            project: self.id.clone(),
            id,
        }
    }

    /// The `project` command to suggest for it, such as `info`, with these flags.
    pub(crate) fn command(&self, name: &str, flags: &[&str]) -> String {
        let words = ["project", name, self.id.as_str()];
        suggest::in_workspace(&self.workspace.id, &[&words, flags].concat())
    }

    /// The command that lists its Managed Worktrees.
    pub(crate) fn worktree_list(&self) -> String {
        let words = ["worktree", "list", "--project", self.id.as_str()];
        suggest::in_workspace(&self.workspace.id, &words)
    }
}

/// What adding a Project did.
pub(crate) struct Added {
    pub(crate) project: ProjectLink,
    /// False when the same Project was already registered, as by an earlier attempt.
    pub(crate) new: bool,
    /// The other Workspaces that link it, by Workspace Id.
    pub(crate) other_workspaces: Vec<Id>,
}

impl Store {
    /// Registers a Project in a Workspace, unless its Project Id or its Repository is taken there.
    /// Registering it again exactly as it is changes nothing. The Repository was checked at the
    /// root the Workspace had then, which must still be its root.
    pub(crate) fn add_project(&self, project: &ProjectLink) -> Result<Added, Failure> {
        self.write(|transaction| {
            current(transaction, &project.workspace)?;
            let id = &project.workspace.id;
            let other_workspaces = others(transaction, &project.workspace, &project.id)?;
            if let Some(existing) = find(transaction, &project.workspace, &project.id)? {
                if existing.repository == project.repository
                    && existing.setup_hook == project.setup_hook
                {
                    return Ok(Added {
                        project: existing,
                        new: false,
                        other_workspaces,
                    });
                }
                return Err(exists(&existing, &project.repository).into());
            }
            if let Some(other) = at(transaction, &project.workspace, &project.repository)? {
                return Err(registered(&other).into());
            }
            match transaction.execute(
                "INSERT INTO projects (workspace, slug, repository, setup_hook) VALUES (?1, ?2, ?3, ?4)",
                (
                    id.as_str(),
                    project.id.as_str(),
                    &project.repository,
                    &project.setup_hook,
                ),
            ) {
                Ok(_) => Ok(Added {
                    project: project.clone(),
                    new: true,
                    other_workspaces,
                }),
                // The checks above leave only a concurrent writer, which the store's lock rules
                // out; the constraints hold the rule all the same.
                Err(error) if is_unique_violation(&error) => Err(Failure::new(
                    Word::ProjectExists,
                    format!(
                        "the Project {} or its Repository is already registered in Workspace {}.",
                        project.id, project.workspace.id
                    ),
                )
                .into()),
                Err(error) => Err(error.into()),
            }
        })
    }

    /// A Workspace's Projects, by Project Id.
    pub(crate) fn projects(&self, workspace: &Workspace) -> Result<Vec<ProjectLink>, Failure> {
        self.read(|transaction| all(transaction, workspace))
    }

    /// Every Project Link on the machine, by Project Id, then by Workspace Id.
    pub(crate) fn every_project_link(&self) -> Result<Vec<ProjectLink>, Failure> {
        self.read(|transaction| {
            let mut found = Vec::new();
            for workspace in workspaces::all(transaction)? {
                found.extend(all(transaction, &workspace)?);
            }
            // Stable, so the Project Links of one Project stay by Workspace Id.
            found.sort_by(|one, other| one.id.cmp(&other.id));
            Ok(found)
        })
    }

    /// Every Project Link of a Project, by Workspace Id.
    pub(crate) fn project_links(&self, id: &Id) -> Result<Vec<ProjectLink>, Failure> {
        self.read(|transaction| project_links(transaction, id))
    }

    /// The Workspaces besides this one that link a Project, by Workspace Id.
    pub(crate) fn other_workspaces(
        &self,
        workspace: &Workspace,
        id: &Id,
    ) -> Result<Vec<Id>, Failure> {
        self.read(|transaction| others(transaction, workspace, id))
    }

    /// One Project of a Workspace.
    pub(crate) fn project(&self, workspace: &Workspace, id: &Id) -> Result<ProjectLink, Failure> {
        self.read(|transaction| {
            find(transaction, workspace, id)?.ok_or_else(|| unknown(workspace, id).into())
        })
    }

    /// Re-points a Project, as it was selected, at another Repository of its Workspace Root,
    /// unless it has a Managed Worktree or another Project has that Repository.
    pub(crate) fn move_project(
        &self,
        project: &ProjectLink,
        repository: &str,
    ) -> Result<ProjectLink, Failure> {
        self.write(|transaction| {
            worktrees::unchanged(transaction, project)?;
            let (workspace, id) = (&project.workspace, &project.id);
            worktrees::none_remain(transaction, workspace, Some(id), "moved")?;
            if let Some(other) = at(transaction, workspace, repository)? {
                return Err(registered(&other).into());
            }
            transaction.execute(
                "UPDATE projects SET repository = ?3 WHERE workspace = ?1 AND slug = ?2",
                (workspace.id.as_str(), id.as_str(), repository),
            )?;
            find(transaction, workspace, id)?.ok_or_else(|| unknown(workspace, id).into())
        })
    }

    /// Removes a Project from a Workspace, refused while it has a Managed Worktree, and refused with
    /// `unknown-project` when the Workspace has no such Project. Returns the Workspaces that
    /// still link it, by Workspace Id.
    pub(crate) fn remove_project(
        &self,
        workspace: &Workspace,
        id: &Id,
    ) -> Result<Vec<Id>, Failure> {
        self.write(|transaction| {
            current(transaction, workspace)?;
            if find(transaction, workspace, id)?.is_none() {
                return Err(unknown(workspace, id).into());
            }
            worktrees::none_remain(transaction, workspace, Some(id), "removed")?;
            transaction.execute(
                "DELETE FROM projects WHERE workspace = ?1 AND slug = ?2",
                (workspace.id.as_str(), id.as_str()),
            )?;
            others(transaction, workspace, id)
        })
    }

    /// Sets a Project's Setup Hook, or clears it with none.
    pub(crate) fn set_setup_hook(
        &self,
        workspace: &Workspace,
        id: &Id,
        setup_hook: Option<&str>,
    ) -> Result<ProjectLink, Failure> {
        self.write(|transaction| {
            let changed = transaction.execute(
                "UPDATE projects SET setup_hook = ?3 WHERE workspace = ?1 AND slug = ?2",
                (workspace.id.as_str(), id.as_str(), setup_hook),
            )?;
            if changed == 0 {
                return Err(unknown(workspace, id).into());
            }
            find(transaction, workspace, id)?.ok_or_else(|| unknown(workspace, id).into())
        })
    }
}

/// Refuses a Workspace that is gone or has another root since it was selected.
pub(super) fn current(transaction: &Transaction<'_>, workspace: &Workspace) -> Result<(), Abort> {
    match workspaces::find(transaction, &workspace.id)? {
        Some(now) if now.root == workspace.root => Ok(()),
        Some(_) => Err(Failure::refused(format!(
            "Workspace {} moved while this ran. Nothing was changed; run it again.",
            workspace.id
        ))
        .into()),
        None => Err(workspaces::unknown(&workspace.id).into()),
    }
}

/// A Workspace's Projects, by Project Id.
pub(super) fn all(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
) -> Result<Vec<ProjectLink>, Abort> {
    let mut statement = transaction.prepare(
        "SELECT slug, repository, setup_hook FROM projects WHERE workspace = ?1 ORDER BY slug",
    )?;
    let rows = statement.query_map([workspace.id.as_str()], |row| project_link(workspace, row))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn find(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
    id: &Id,
) -> Result<Option<ProjectLink>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT slug, repository, setup_hook FROM projects WHERE workspace = ?1 AND slug = ?2",
            [workspace.id.as_str(), id.as_str()],
            |row| project_link(workspace, row),
        )
        .optional()?)
}

/// Every Project Link of a Project, by Workspace Id.
fn project_links(transaction: &Transaction<'_>, id: &Id) -> Result<Vec<ProjectLink>, Abort> {
    let mut found = Vec::new();
    for workspace in workspaces::all(transaction)? {
        found.extend(find(transaction, &workspace, id)?);
    }
    Ok(found)
}

/// The Workspaces besides this one that link a Project, by Workspace Id.
fn others(transaction: &Transaction<'_>, workspace: &Workspace, id: &Id) -> Result<Vec<Id>, Abort> {
    let others = project_links(transaction, id)?.into_iter();
    Ok(others
        .map(|project| project.workspace.id)
        .filter(|other| *other != workspace.id)
        .collect())
}

fn at(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
    repository: &str,
) -> Result<Option<ProjectLink>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT slug, repository, setup_hook FROM projects WHERE workspace = ?1 AND repository = ?2",
            [workspace.id.as_str(), repository],
            |row| project_link(workspace, row),
        )
        .optional()?)
}

fn project_link(workspace: &Workspace, row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectLink> {
    let id: String = row.get(0)?;
    let id = Id::try_from(id).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(ProjectLink {
        workspace: workspace.clone(),
        id,
        repository: row.get(1)?,
        setup_hook: row.get(2)?,
    })
}

fn unknown(workspace: &Workspace, id: &Id) -> Failure {
    Failure::new(
        Word::UnknownProject,
        format!("Workspace {} has no Project {id}.", workspace.id),
    )
    .hint(suggest::in_workspace(&workspace.id, &["project", "list"]))
}

fn registered(other: &ProjectLink) -> Failure {
    let (id, workspace) = (&other.id, &other.workspace.id);
    Failure::new(
        Word::RepositoryRegistered,
        format!(
            "the Repository at {} is already registered in Workspace {workspace} as the Project {id}.",
            printable(&other.repository),
        ),
    )
    .hint(other.command("info", &[]))
}

fn exists(existing: &ProjectLink, repository: &str) -> Failure {
    let (id, workspace) = (&existing.id, &existing.workspace.id);
    if existing.repository == repository {
        return Failure::new(
            Word::ProjectExists,
            format!(
                "the Project {id} is already registered in Workspace {workspace} with another Setup Hook. Change it with project edit."
            ),
        )
        .hint(existing.command("edit", &["--setup-hook", "<command>"]));
    }
    Failure::new(
        Word::ProjectExists,
        format!(
            "the Project {id} is already registered in Workspace {workspace} with the Repository at {}. A Project has one Repository in a Workspace.",
            printable(&existing.repository)
        ),
    )
    .hint(existing.command("info", &[]))
}
