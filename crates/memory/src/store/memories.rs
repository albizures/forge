//! Memories, with their Project Scopes and Confirmations.
use super::{Abort, Store, projects};
use crate::{
    failure::{Failure, Word},
    ids::ProjectId,
    memory::{Author, Body, BodyEdit, Confirmation, Edit, Memory, NewMemory, Summary},
};
use rusqlite::{OptionalExtension, Row, Transaction};
use std::{cmp::Reverse, collections::BTreeSet};

/// A Memory after an edit, and before it.
pub(crate) struct Edited {
    pub(crate) memory: Memory,
    pub(crate) previous: Memory,
    /// False when it already was what the edit asks for.
    pub(crate) changed: bool,
}

impl Store {
    /// Adds a Memory, written now.
    pub(crate) fn add_memory(&self, new: &NewMemory, now: i64) -> Result<Memory, Failure> {
        self.write(|transaction| {
            check_scope(transaction, &new.project_scope)?;
            check_unused(transaction, new.summary.as_str(), &new.project_scope)?;
            transaction.execute(
                "INSERT INTO memories (summary, body, author, created, written)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                (
                    new.summary.as_str(),
                    new.body.as_ref().map(Body::as_str),
                    new.author.as_ref().map(Author::as_str),
                    now,
                ),
            )?;
            let id = transaction.last_insert_rowid();
            apply_to(transaction, id, &new.project_scope)?;
            find(transaction, id)
        })
    }

    /// These Memories, in this order.
    pub(crate) fn memories_of(&self, ids: &[i64]) -> Result<Vec<Memory>, Failure> {
        self.read(|transaction| ids.iter().map(|id| find(transaction, *id)).collect())
    }

    /// Every Memory, the most recently written or confirmed first. Of two from the same moment, the
    /// newer one is first.
    pub(crate) fn memories(&self) -> Result<Vec<Memory>, Failure> {
        self.read(|transaction| {
            let mut memories = transaction
                .prepare(ROWS)?
                .query_map([], memory)?
                .map(|memory| complete(transaction, memory?))
                .collect::<Result<Vec<_>, _>>()?;
            memories.sort_by_key(|memory| Reverse((memory.touched(), memory.id)));
            Ok(memories)
        })
    }

    /// Edits a Memory in place. New text is written now, by this author or nobody named, and has no
    /// Confirmations.
    pub(crate) fn edit_memory(&self, id: i64, edit: &Edit, now: i64) -> Result<Edited, Failure> {
        let (edited, new_text) = self.write(|transaction| {
            let previous = find(transaction, id)?;
            let summary = edit
                .summary
                .as_ref()
                .map_or(previous.summary.as_str(), Summary::as_str);
            let body = match &edit.body {
                BodyEdit::Keep => previous.body.as_deref(),
                BodyEdit::Remove => None,
                BodyEdit::Replace(body) => Some(body.as_str()),
            };
            let scope = match &edit.project_scope {
                Some(scope) => scope,
                None => &previous.project_scope.iter().cloned().collect(),
            };
            let new_summary = summary != previous.summary;
            let new_text = new_summary || body != previous.body.as_deref();
            let new_scope = !scope.iter().eq(&previous.project_scope);
            check_scope(transaction, scope)?;
            if new_summary {
                check_unused(transaction, summary, scope)?;
            }
            if new_scope {
                transaction.execute("DELETE FROM project_scopes WHERE memory = ?1", [id])?;
                apply_to(transaction, id, scope)?;
            }
            if new_text {
                transaction.execute(
                    "UPDATE memories SET summary = ?2, body = ?3, author = ?4, written = ?5
                     WHERE id = ?1",
                    (
                        id,
                        summary,
                        body,
                        edit.author.as_ref().map(Author::as_str),
                        now,
                    ),
                )?;
                transaction.execute("DELETE FROM confirmations WHERE memory = ?1", [id])?;
            }
            let edited = Edited {
                memory: find(transaction, id)?,
                previous,
                changed: new_text || new_scope,
            };
            Ok((edited, new_text))
        })?;
        if new_text {
            self.erase_remains();
        }
        Ok(edited)
    }

    /// Adds a Confirmation, made now, to a Memory.
    pub(crate) fn confirm_memory(
        &self,
        id: i64,
        author: Option<&Author>,
        now: i64,
    ) -> Result<Memory, Failure> {
        self.write(|transaction| {
            find(transaction, id)?;
            transaction.execute(
                "INSERT INTO confirmations (memory, at, author) VALUES (?1, ?2, ?3)",
                (id, now, author.map(Author::as_str)),
            )?;
            find(transaction, id)
        })
    }

    /// Deletes a Memory, with its Project Scope and Confirmations, and returns what it was.
    pub(crate) fn remove_memory(&self, id: i64) -> Result<Memory, Failure> {
        let removed = self.write(|transaction| {
            let memory = find(transaction, id)?;
            transaction.execute("DELETE FROM memories WHERE id = ?1", [id])?;
            Ok(memory)
        })?;
        self.erase_remains();
        Ok(removed)
    }
}

/// Refuses a Project Scope that names a Project which is not registered.
fn check_scope(transaction: &Transaction<'_>, scope: &BTreeSet<ProjectId>) -> Result<(), Abort> {
    scope
        .iter()
        .try_for_each(|project| projects::check_registered(transaction, project))
}

/// Makes this the Project Scope of a Memory that has none yet.
fn apply_to(
    transaction: &Transaction<'_>,
    id: i64,
    scope: &BTreeSet<ProjectId>,
) -> rusqlite::Result<()> {
    for project in scope {
        transaction.execute(
            "INSERT INTO project_scopes (memory, project) VALUES (?1, ?2)",
            (id, project.as_str()),
        )?;
    }
    Ok(())
}

/// Refuses a Summary that a Memory already has, with how to make that one apply to this Project
/// Scope too.
fn check_unused(
    transaction: &Transaction<'_>,
    summary: &str,
    wanted: &BTreeSet<ProjectId>,
) -> Result<(), Abort> {
    let other = transaction
        .query_row(
            "SELECT id FROM memories WHERE summary = ?1",
            [summary],
            |row| row.get(0),
        )
        .optional()?;
    match other {
        Some(id) => Err(exists(&find(transaction, id)?, wanted).into()),
        None => Ok(()),
    }
}

/// The hint only ever widens where the Memory applies: an edit replaces the whole scope, so it names
/// what is there already too.
fn exists(memory: &Memory, wanted: &BTreeSet<ProjectId>) -> Failure {
    let id = memory.id;
    let present: BTreeSet<&ProjectId> = memory.project_scope.iter().collect();
    let both: BTreeSet<&ProjectId> = present.iter().copied().chain(wanted).collect();
    let joined = |ids: &BTreeSet<&ProjectId>, separator| {
        let ids: Vec<&str> = ids.iter().map(|id| id.as_str()).collect();
        ids.join(separator)
    };
    let hint = if !present.is_empty() && wanted.is_empty() {
        format!("forge-memory edit {id} --no-projects")
    } else if present.is_empty() || both == present {
        // It applies there already.
        format!("forge-memory show {id}")
    } else {
        let projects = joined(&both, " --project ");
        format!("forge-memory edit {id} --project {projects}")
    };
    let applies = if present.is_empty() {
        "everywhere".to_owned()
    } else {
        format!("to {}", joined(&present, ", "))
    };
    Failure::new(
        Word::MemoryExists,
        format!(
            "Memory {id} already has this Summary. It applies {applies}; an edit of its Project Scope replaces all of it."
        ),
    )
    .hint(hint)
}

/// The Memory with this id, refused with `unknown-memory` when there is none.
fn find(transaction: &Transaction<'_>, id: i64) -> Result<Memory, Abort> {
    let memory = transaction
        .prepare_cached(&format!("{ROWS} WHERE id = ?1"))?
        .query_row([id], memory)
        .optional()?
        .ok_or_else(|| {
            Failure::new(
                Word::UnknownMemory,
                format!("there is no Memory {id}. It may have been removed."),
            )
        })?;
    Ok(complete(transaction, memory)?)
}

/// The rows that [`memory`] reads, with their columns in its order.
const ROWS: &str = "SELECT id, summary, body, author, created, written FROM memories";

/// Reads a Memory from its own row, which holds neither its Project Scope nor its Confirmations.
fn memory(row: &Row<'_>) -> rusqlite::Result<Memory> {
    Ok(Memory {
        id: row.get(0)?,
        summary: row.get(1)?,
        body: row.get(2)?,
        author: row.get(3)?,
        created: row.get(4)?,
        written: row.get(5)?,
        project_scope: Vec::new(),
        confirmations: Vec::new(),
    })
}

/// Reads the rest of a Memory.
fn complete(transaction: &Transaction<'_>, mut memory: Memory) -> rusqlite::Result<Memory> {
    memory.project_scope = transaction
        .prepare_cached("SELECT project FROM project_scopes WHERE memory = ?1 ORDER BY project")?
        .query_map([memory.id], |row| projects::id(row, 0))?
        .collect::<Result<_, _>>()?;
    memory.confirmations = transaction
        .prepare_cached("SELECT at, author FROM confirmations WHERE memory = ?1 ORDER BY id")?
        .query_map([memory.id], |row| {
            Ok(Confirmation {
                at: row.get(0)?,
                author: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(memory)
}
