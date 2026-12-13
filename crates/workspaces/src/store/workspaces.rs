//! Registered Workspaces.
use super::{Abort, Store, is_unique_violation, projects, worktrees};
use crate::{
    failure::{Failure, Word},
    ids::Id,
    paths::printable,
    roots::{self, Overlap},
    store::Registration,
    wire::workspace::Workspace,
};
use rusqlite::{OptionalExtension, Transaction};
use std::path::Path;

/// What adding a Workspace did.
pub(crate) struct Added {
    pub(crate) workspace: Workspace,
    /// False when the same Workspace was already registered, as by an earlier attempt.
    pub(crate) new: bool,
}

impl Store {
    /// Registers a Workspace at a canonical root, unless the id is taken or the root overlaps
    /// another. Registering it again exactly as it is changes nothing.
    pub(crate) fn add_workspace(&self, id: &Id, root: &str) -> Result<Added, Failure> {
        let workspace = Workspace {
            id: id.clone(),
            root: root.to_owned(),
        };
        self.write(|transaction| {
            if let Some(existing) = find(transaction, id)? {
                if existing.root == root {
                    return Ok(Added {
                        workspace,
                        new: false,
                    });
                }
                return Err(exists(&existing).into());
            }
            apart(transaction, None, root)?;
            match transaction.execute(
                "INSERT INTO workspaces (id, root) VALUES (?1, ?2)",
                (id.as_str(), root),
            ) {
                Ok(_) => Ok(Added {
                    workspace,
                    new: true,
                }),
                // Only a concurrent writer could get here, and the store's lock rules that out;
                // the constraint is what holds the rule all the same.
                Err(error) if is_unique_violation(&error) => Err(Failure::new(
                    Word::WorkspaceExists,
                    format!("Workspace {id} or its root is already registered."),
                )
                .into()),
                Err(error) => Err(error.into()),
            }
        })
    }

    /// One Workspace.
    pub(crate) fn workspace(&self, id: &Id) -> Result<Workspace, Failure> {
        self.read(|transaction| find(transaction, id)?.ok_or_else(|| unknown(id).into()))
    }

    /// Re-points a Workspace at a new canonical root, where each of its Projects' Repositories was
    /// found at the same relative path. Refused while it has a Managed Worktree, if the new root
    /// overlaps another Workspace's, or if anything changed since it was selected and checked.
    pub(crate) fn move_workspace(
        &self,
        workspace: &Workspace,
        checked: &[Registration],
        root: &str,
    ) -> Result<Workspace, Failure> {
        self.write(|transaction| {
            projects::current(transaction, workspace)?;
            let now = projects::all(transaction, workspace)?;
            let paths = |projects: &[Registration]| {
                projects
                    .iter()
                    .map(|project| (project.slug.clone(), project.repository.clone()))
                    .collect::<Vec<_>>()
            };
            if paths(&now) != paths(checked) {
                return Err(Failure::refused(format!(
                    "the Projects of Workspace {} changed while this ran. Nothing was changed; run it again.",
                    workspace.id
                ))
                .into());
            }
            worktrees::none_remain(transaction, workspace, None, "moved")?;
            apart(transaction, Some(&workspace.id), root)?;
            transaction.execute(
                "UPDATE workspaces SET root = ?2 WHERE id = ?1",
                (workspace.id.as_str(), root),
            )?;
            Ok(Workspace {
                id: workspace.id.clone(),
                root: root.to_owned(),
            })
        })
    }

    /// Removes a Workspace and its Projects together, refused while it has a Managed Worktree, and
    /// refused with `unknown-workspace` when no such Workspace is registered.
    pub(crate) fn remove_workspace(&self, id: &Id) -> Result<(), Failure> {
        self.write(|transaction| {
            let Some(workspace) = find(transaction, id)? else {
                return Err(unknown(id).into());
            };
            worktrees::none_remain(transaction, &workspace, None, "removed")?;
            transaction.execute("DELETE FROM projects WHERE workspace = ?1", [id.as_str()])?;
            transaction.execute("DELETE FROM workspaces WHERE id = ?1", [id.as_str()])?;
            Ok(())
        })
    }

    /// Refuses a root for a Workspace that would overlap another Workspace's root.
    pub(crate) fn check_apart(&self, id: &Id, root: &str) -> Result<(), Failure> {
        self.read(|transaction| apart(transaction, Some(id), root))
    }

    /// Every Workspace, by id.
    pub(crate) fn workspaces(&self) -> Result<Vec<Workspace>, Failure> {
        self.read(all)
    }
}

pub(super) fn find(transaction: &Transaction<'_>, id: &Id) -> Result<Option<Workspace>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT id, root FROM workspaces WHERE id = ?1",
            [id.as_str()],
            row,
        )
        .optional()?)
}

/// Refuses a root that overlaps the root of a Workspace other than this one.
fn apart(transaction: &Transaction<'_>, id: Option<&Id>, root: &str) -> Result<(), Abort> {
    for other in all(transaction)? {
        if Some(&other.id) == id {
            continue;
        }
        if let Some(overlap) = roots::overlap(Path::new(root), Path::new(&other.root)) {
            return Err(overlapping(root, &other, &overlap).into());
        }
    }
    Ok(())
}

pub(super) fn all(transaction: &Transaction<'_>) -> Result<Vec<Workspace>, Abort> {
    let mut statement = transaction.prepare("SELECT id, root FROM workspaces ORDER BY id")?;
    let rows = statement.query_map([], row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Workspace> {
    let id: String = row.get(0)?;
    let id = Id::try_from(id).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(Workspace {
        id,
        root: row.get(1)?,
    })
}

pub(super) fn unknown(id: &Id) -> Failure {
    Failure::new(
        Word::UnknownWorkspace,
        format!("no Workspace {id} is registered on this machine."),
    )
    .hint("forge-workspaces workspace list")
}

fn exists(existing: &Workspace) -> Failure {
    Failure::new(
        Word::WorkspaceExists,
        format!(
            "Workspace {} is already registered at {}. Workspace Ids are immutable and unique on this machine.",
            existing.id,
            printable(&existing.root)
        ),
    )
    .hint("forge-workspaces workspace list")
}

fn overlapping(root: &str, other: &Workspace, overlap: &Overlap) -> Failure {
    let (root, theirs) = (printable(root), printable(&other.root));
    let how = match overlap {
        Overlap::Same => format!("{root} is already the root of Workspace {}", other.id),
        Overlap::Inside => format!(
            "{root} lies inside {theirs}, the root of Workspace {}",
            other.id
        ),
        Overlap::Holds => format!("{root} holds {theirs}, the root of Workspace {}", other.id),
    };
    Failure::new(
        Word::RootOverlap,
        format!("{how}. Every path belongs to at most one Workspace."),
    )
    .hint("forge-workspaces workspace list")
}
