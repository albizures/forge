//! Registered Projects.
use super::{Abort, Store, is_unique_violation, workspaces, worktrees};
use crate::{
    failure::{Failure, Word},
    ids::{Id, ProjectReference},
    layout::WorktreeKey,
    paths::printable,
    wire::workspace::Workspace,
};
use rusqlite::{OptionalExtension, Transaction};

/// A Project as it is stored, with its Workspace.
#[derive(Clone, Debug)]
pub(crate) struct Registration {
    pub(crate) workspace: Workspace,
    pub(crate) slug: Id,
    /// Relative to the Workspace Root; `.` for the root itself.
    pub(crate) repository: String,
    pub(crate) setup_hook: Option<String>,
}

impl Registration {
    pub(crate) fn reference(&self) -> ProjectReference<'_> {
        ProjectReference::new(&self.workspace.id, &self.slug)
    }

    /// The key of this Project's Managed Worktree with a Worktree Id.
    pub(crate) fn worktree(&self, id: Id) -> WorktreeKey {
        WorktreeKey {
            workspace: self.workspace.clone(),
            slug: self.slug.clone(),
            id,
        }
    }
}

/// What adding a Project did.
pub(crate) struct Added {
    pub(crate) project: Registration,
    /// False when the same Project was already registered, as by an earlier attempt.
    pub(crate) new: bool,
}

impl Store {
    /// Registers a Project in a Workspace, unless its Slug or its Repository is taken there.
    /// Registering it again exactly as it is changes nothing. The Repository was checked at the
    /// root the Workspace had then, which must still be its root.
    pub(crate) fn add_project(&self, project: &Registration) -> Result<Added, Failure> {
        self.write(|transaction| {
            current(transaction, &project.workspace)?;
            let id = &project.workspace.id;
            if let Some(existing) = find(transaction, &project.workspace, &project.slug)? {
                if existing.repository == project.repository
                    && existing.setup_hook == project.setup_hook
                {
                    return Ok(Added {
                        project: existing,
                        new: false,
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
                    project.slug.as_str(),
                    &project.repository,
                    &project.setup_hook,
                ),
            ) {
                Ok(_) => Ok(Added {
                    project: project.clone(),
                    new: true,
                }),
                // The checks above leave only a concurrent writer, which the store's lock rules
                // out; the constraints hold the rule all the same.
                Err(error) if is_unique_violation(&error) => Err(Failure::new(
                    Word::ProjectExists,
                    format!(
                        "the Project {} or its Repository is already registered.",
                        project.reference()
                    ),
                )
                .into()),
                Err(error) => Err(error.into()),
            }
        })
    }

    /// A Workspace's Projects, by Slug.
    pub(crate) fn projects(&self, workspace: &Workspace) -> Result<Vec<Registration>, Failure> {
        self.read(|transaction| all(transaction, workspace))
    }

    /// The Projects with a Slug in every Workspace that has one, by Workspace Id.
    pub(crate) fn projects_with(&self, slug: &Id) -> Result<Vec<Registration>, Failure> {
        self.read(|transaction| {
            let mut found = Vec::new();
            for workspace in workspaces::all(transaction)? {
                found.extend(find(transaction, &workspace, slug)?);
            }
            Ok(found)
        })
    }

    /// One Project of a Workspace.
    pub(crate) fn project(
        &self,
        workspace: &Workspace,
        slug: &Id,
    ) -> Result<Registration, Failure> {
        self.read(|transaction| {
            find(transaction, workspace, slug)?.ok_or_else(|| unknown(workspace, slug).into())
        })
    }

    /// Re-points a Project, as it was selected, at another Repository of its Workspace Root,
    /// unless it has a Managed Worktree or another Project has that Repository.
    pub(crate) fn move_project(
        &self,
        project: &Registration,
        repository: &str,
    ) -> Result<Registration, Failure> {
        self.write(|transaction| {
            worktrees::unchanged(transaction, project)?;
            let (workspace, slug) = (&project.workspace, &project.slug);
            worktrees::none_remain(transaction, workspace, Some(slug), "moved")?;
            if let Some(other) = at(transaction, workspace, repository)? {
                return Err(registered(&other).into());
            }
            transaction.execute(
                "UPDATE projects SET repository = ?3 WHERE workspace = ?1 AND slug = ?2",
                (workspace.id.as_str(), slug.as_str(), repository),
            )?;
            find(transaction, workspace, slug)?.ok_or_else(|| unknown(workspace, slug).into())
        })
    }

    /// Removes a Project's registration, refused while it has a Managed Worktree, and refused with
    /// `unknown-project` when the Workspace has no such Project.
    pub(crate) fn remove_project(&self, workspace: &Workspace, slug: &Id) -> Result<(), Failure> {
        self.write(|transaction| {
            current(transaction, workspace)?;
            if find(transaction, workspace, slug)?.is_none() {
                return Err(unknown(workspace, slug).into());
            }
            worktrees::none_remain(transaction, workspace, Some(slug), "removed")?;
            transaction.execute(
                "DELETE FROM projects WHERE workspace = ?1 AND slug = ?2",
                (workspace.id.as_str(), slug.as_str()),
            )?;
            Ok(())
        })
    }

    /// Sets a Project's Setup Hook, or clears it with none.
    pub(crate) fn set_setup_hook(
        &self,
        workspace: &Workspace,
        slug: &Id,
        setup_hook: Option<&str>,
    ) -> Result<Registration, Failure> {
        self.write(|transaction| {
            let changed = transaction.execute(
                "UPDATE projects SET setup_hook = ?3 WHERE workspace = ?1 AND slug = ?2",
                (workspace.id.as_str(), slug.as_str(), setup_hook),
            )?;
            if changed == 0 {
                return Err(unknown(workspace, slug).into());
            }
            find(transaction, workspace, slug)?.ok_or_else(|| unknown(workspace, slug).into())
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

/// A Workspace's Projects, by Slug.
pub(super) fn all(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
) -> Result<Vec<Registration>, Abort> {
    let mut statement = transaction.prepare(
        "SELECT slug, repository, setup_hook FROM projects WHERE workspace = ?1 ORDER BY slug",
    )?;
    let rows = statement.query_map([workspace.id.as_str()], |row| registration(workspace, row))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn find(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
    slug: &Id,
) -> Result<Option<Registration>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT slug, repository, setup_hook FROM projects WHERE workspace = ?1 AND slug = ?2",
            [workspace.id.as_str(), slug.as_str()],
            |row| registration(workspace, row),
        )
        .optional()?)
}

fn at(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
    repository: &str,
) -> Result<Option<Registration>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT slug, repository, setup_hook FROM projects WHERE workspace = ?1 AND repository = ?2",
            [workspace.id.as_str(), repository],
            |row| registration(workspace, row),
        )
        .optional()?)
}

fn registration(workspace: &Workspace, row: &rusqlite::Row<'_>) -> rusqlite::Result<Registration> {
    let slug: String = row.get(0)?;
    let slug = Id::try_from(slug).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(Registration {
        workspace: workspace.clone(),
        slug,
        repository: row.get(1)?,
        setup_hook: row.get(2)?,
    })
}

fn unknown(workspace: &Workspace, slug: &Id) -> Failure {
    Failure::new(
        Word::UnknownProject,
        format!("Workspace {} has no Project {slug}.", workspace.id),
    )
    .hint(format!(
        "forge-workspaces project list --workspace {}",
        workspace.id
    ))
}

fn registered(other: &Registration) -> Failure {
    let reference = other.reference();
    Failure::new(
        Word::RepositoryRegistered,
        format!(
            "the Repository at {} is already registered as the Project {reference}.",
            printable(&other.repository),
        ),
    )
    .hint(format!("forge-workspaces project info {reference}"))
}

fn exists(existing: &Registration, repository: &str) -> Failure {
    let reference = existing.reference();
    if existing.repository == repository {
        return Failure::new(
            Word::ProjectExists,
            format!(
                "the Project {reference} is already registered with another Setup Hook. Change it with project edit."
            ),
        )
        .hint(format!(
            "forge-workspaces project edit {reference} --setup-hook <command>"
        ));
    }
    Failure::new(
        Word::ProjectExists,
        format!(
            "the Project {reference} is already registered with the Repository at {}. Slugs are immutable and unique in their Workspace.",
            printable(&existing.repository)
        ),
    )
    .hint(format!("forge-workspaces project info {reference}"))
}
