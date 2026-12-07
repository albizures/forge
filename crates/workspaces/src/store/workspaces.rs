//! Registered Workspaces.
use super::{Abort, Store, is_unique_violation};
use crate::{
    failure::{Failure, Word},
    ids::Id,
    paths::printable,
    roots::{self, Overlap},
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
            for other in all(transaction)? {
                if let Some(overlap) = roots::overlap(Path::new(root), Path::new(&other.root)) {
                    return Err(overlapping(root, &other, &overlap).into());
                }
            }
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

fn all(transaction: &Transaction<'_>) -> Result<Vec<Workspace>, Abort> {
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
