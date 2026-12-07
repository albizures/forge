//! Managed Worktrees: one row each, holding only its state. Its path is derived and its branch is
//! git's.
use super::{Abort, Store, projects};
use crate::{
    failure::{Failure, Word},
    ids::{Id, ProjectReference},
    store::Registration,
    wire::{workspace::Workspace, worktree::State},
};
use rusqlite::{OptionalExtension, Transaction};

/// A Managed Worktree as it is stored, with its Workspace.
#[derive(Clone, Debug)]
pub(crate) struct Stored {
    pub(crate) workspace: Workspace,
    pub(crate) slug: Id,
    pub(crate) id: Id,
    pub(crate) state: State,
}

/// What starting a create, or adopting a worktree, found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Begun {
    /// There was no row, and now one is committed: `creating` for a create.
    New,
    /// A row was there already, in this state, and is unchanged.
    Existing(State),
}

impl Store {
    /// Commits a `creating` row for a Managed Worktree of a Project, unless one exists, before
    /// anything is done on disk. The Project was selected as it was then, which must still be so.
    pub(crate) fn begin_worktree(&self, project: &Registration, id: &Id) -> Result<Begun, Failure> {
        self.insert_worktree(project, id, State::Creating)
    }

    /// Commits a row for a Managed Worktree that git already has at its fixed path, in the state
    /// it is adopted in, unless one exists. The Project was selected as it was then, which must
    /// still be so.
    pub(crate) fn adopt_worktree(
        &self,
        project: &Registration,
        id: &Id,
        state: State,
    ) -> Result<Begun, Failure> {
        self.insert_worktree(project, id, state)
    }

    fn insert_worktree(
        &self,
        project: &Registration,
        id: &Id,
        new: State,
    ) -> Result<Begun, Failure> {
        self.write(|transaction| {
            unchanged(transaction, project)?;
            if let Some(state) = state(transaction, &project.workspace, &project.slug, id)? {
                return Ok(Begun::Existing(state));
            }
            transaction.execute(
                "INSERT INTO worktrees (workspace, slug, worktree, state) VALUES (?1, ?2, ?3, ?4)",
                (
                    project.workspace.id.as_str(),
                    project.slug.as_str(),
                    id.as_str(),
                    new.text(),
                ),
            )?;
            Ok(Begun::New)
        })
    }

    /// Moves a Managed Worktree from one state to another, refused if it is no longer in the
    /// first: whatever was observed outside the store is only true of that state.
    pub(crate) fn move_worktree(
        &self,
        workspace: &Workspace,
        slug: &Id,
        id: &Id,
        from: State,
        to: State,
    ) -> Result<(), Failure> {
        self.write(|transaction| {
            let changed = transaction.execute(
                "UPDATE worktrees SET state = ?5 WHERE workspace = ?1 AND slug = ?2 AND worktree = ?3 AND state = ?4",
                (
                    workspace.id.as_str(),
                    slug.as_str(),
                    id.as_str(),
                    from.text(),
                    to.text(),
                ),
            )?;
            if changed == 0 {
                return Err(Failure::refused(format!(
                    "the Managed Worktree {} {id} changed while this ran. Run it again.",
                    ProjectReference::new(&workspace.id, slug)
                ))
                .into());
            }
            Ok(())
        })
    }

    /// Deletes a Managed Worktree's row, once nothing of it is left to lose. Its Worktree Id can
    /// then be used again. Deleting a row that is already gone changes nothing.
    pub(crate) fn delete_worktree(
        &self,
        workspace: &Workspace,
        slug: &Id,
        id: &Id,
    ) -> Result<(), Failure> {
        self.write(|transaction| {
            transaction.execute(
                "DELETE FROM worktrees WHERE workspace = ?1 AND slug = ?2 AND worktree = ?3",
                [workspace.id.as_str(), slug.as_str(), id.as_str()],
            )?;
            Ok(())
        })
    }

    /// One Managed Worktree's state, if it exists.
    pub(crate) fn worktree(
        &self,
        workspace: &Workspace,
        slug: &Id,
        id: &Id,
    ) -> Result<Option<State>, Failure> {
        self.read(|transaction| state(transaction, workspace, slug, id))
    }

    /// A Workspace's Managed Worktrees, or one Project's, by Slug and then Worktree Id.
    pub(crate) fn worktrees(
        &self,
        workspace: &Workspace,
        slug: Option<&Id>,
    ) -> Result<Vec<Stored>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare(
                "SELECT slug, worktree, state FROM worktrees
                 WHERE workspace = ?1 AND (?2 IS NULL OR slug = ?2)
                 ORDER BY slug, worktree",
            )?;
            let rows =
                statement.query_map((workspace.id.as_str(), slug.map(Id::as_str)), |row| {
                    Ok(Stored {
                        workspace: workspace.clone(),
                        slug: id(row, 0)?,
                        id: id(row, 1)?,
                        state: stored_state(row, 2)?,
                    })
                })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }
}

/// Refuses a Project that is gone or has another Repository since it was selected.
pub(super) fn unchanged(
    transaction: &Transaction<'_>,
    project: &Registration,
) -> Result<(), Abort> {
    projects::current(transaction, &project.workspace)?;
    match projects::find(transaction, &project.workspace, &project.slug)? {
        Some(now) if now.repository == project.repository => Ok(()),
        Some(_) => Err(Failure::refused(format!(
            "Project {} moved while this ran. Nothing was changed; run it again.",
            project.reference()
        ))
        .into()),
        None => Err(Failure::new(
            Word::UnknownProject,
            format!(
                "Workspace {} has no Project {}.",
                project.workspace.id, project.slug
            ),
        )
        .into()),
    }
}

fn state(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
    slug: &Id,
    id: &Id,
) -> Result<Option<State>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT state FROM worktrees WHERE workspace = ?1 AND slug = ?2 AND worktree = ?3",
            [workspace.id.as_str(), slug.as_str(), id.as_str()],
            |row| stored_state(row, 0),
        )
        .optional()?)
}

fn id(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Id> {
    let text: String = row.get(column)?;
    Id::try_from(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
    })
}

/// A stored state, parsed. The table's check allows only the four, so another is damage.
fn stored_state(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<State> {
    let text: String = row.get(column)?;
    State::parse(&text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            format!("{text:?} is no Managed Worktree state").into(),
        )
    })
}

/// Refuses to move or remove a Workspace, or one Project of it, while it has a Managed Worktree in
/// any state: moving would leave the worktree behind, and removing would orphan it.
pub(super) fn none_remain(
    transaction: &Transaction<'_>,
    workspace: &Workspace,
    slug: Option<&Id>,
    doing: &str,
) -> Result<(), Abort> {
    let mut statement = transaction.prepare(
        "SELECT slug, worktree FROM worktrees
         WHERE workspace = ?1 AND (?2 IS NULL OR slug = ?2)
         ORDER BY slug, worktree",
    )?;
    let remaining = statement
        .query_map((workspace.id.as_str(), slug.map(Id::as_str)), |row| {
            let (slug, worktree) = (id(row, 0)?, id(row, 1)?);
            Ok(format!(
                "{} {worktree}",
                ProjectReference::new(&workspace.id, &slug)
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if remaining.is_empty() {
        return Ok(());
    }
    let (what, list) = match slug {
        Some(slug) => {
            let reference = ProjectReference::new(&workspace.id, slug);
            (
                format!("the Project {reference}"),
                format!("--project {reference}"),
            )
        }
        None => (
            format!("Workspace {}", workspace.id),
            format!("--workspace {}", workspace.id),
        ),
    };
    Err(Failure::new(
        Word::ManagedWorktreesExist,
        format!(
            "{what} cannot be {doing} while it has Managed Worktrees: {}. Remove them with worktree remove first.",
            remaining.join(", ")
        ),
    )
    .hint(format!("forge-workspaces worktree list {list}"))
    .into())
}
