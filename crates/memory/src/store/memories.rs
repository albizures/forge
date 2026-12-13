//! Memories, with their Project Scopes and Confirmations.
use super::{Abort, Store, projects};
use crate::{
    failure::{Failure, Word},
    memory::{Author, Body, Confirmation, Memory, NewMemory, Summary},
};
use rusqlite::{OptionalExtension, Row, Transaction};
use std::cmp::Reverse;

impl Store {
    /// Adds a Memory, written now.
    pub(crate) fn add_memory(&self, new: &NewMemory, now: i64) -> Result<Memory, Failure> {
        self.write(|transaction| {
            for project in &new.project_scope {
                projects::check_registered(transaction, project)?;
            }
            if let Some(other) = with_summary(transaction, &new.summary)? {
                return Err(exists(other).into());
            }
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
            for project in &new.project_scope {
                transaction.execute(
                    "INSERT INTO project_scopes (memory, project) VALUES (?1, ?2)",
                    (id, project.as_str()),
                )?;
            }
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
                .prepare("SELECT id, summary, body, author, created, written FROM memories")?
                .query_map([], memory)?
                .map(|memory| complete(transaction, memory?))
                .collect::<Result<Vec<_>, _>>()?;
            memories.sort_by_key(|memory| Reverse((memory.touched(), memory.id)));
            Ok(memories)
        })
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
}

/// The id of the Memory with this Summary.
fn with_summary(transaction: &Transaction<'_>, summary: &Summary) -> rusqlite::Result<Option<i64>> {
    transaction
        .query_row(
            "SELECT id FROM memories WHERE summary = ?1",
            [summary.as_str()],
            |row| row.get(0),
        )
        .optional()
}

fn exists(id: i64) -> Failure {
    Failure::new(
        Word::MemoryExists,
        format!(
            "Memory {id} already has this Summary. To change where it applies, edit its Project Scope."
        ),
    )
    .hint(format!("forge-memory edit {id} --project <id>"))
}

/// The Memory with this id, refused with `unknown-memory` when there is none.
fn find(transaction: &Transaction<'_>, id: i64) -> Result<Memory, Abort> {
    let memory = transaction
        .prepare_cached(
            "SELECT id, summary, body, author, created, written FROM memories WHERE id = ?1",
        )?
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
