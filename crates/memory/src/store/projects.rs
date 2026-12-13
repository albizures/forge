//! Registered Projects.
use super::{Abort, Store};
use crate::{
    failure::{Failure, Word},
    ids::ProjectId,
};
use rusqlite::Transaction;

impl Store {
    /// Registers a Project, and says whether it is new. One already registered is left as it is.
    pub(crate) fn add_project(&self, id: &ProjectId) -> Result<bool, Failure> {
        self.write(|transaction| {
            let added = transaction.execute(
                "INSERT INTO projects (id) VALUES (?1) ON CONFLICT (id) DO NOTHING",
                [id.as_str()],
            )?;
            Ok(added > 0)
        })
    }

    /// Every Project, by id.
    pub(crate) fn projects(&self) -> Result<Vec<ProjectId>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare("SELECT id FROM projects ORDER BY id")?;
            let rows = statement.query_map([], |row| id(row, 0))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Refuses a Project that is not registered, with the command that registers it.
    pub(crate) fn check_project(&self, id: &ProjectId) -> Result<(), Failure> {
        self.read(|transaction| check_registered(transaction, id))
    }

    /// Removes a Project, refused with `unknown-project` when it is not registered and with
    /// `project-has-memories` while any Memory's Project Scope names it.
    pub(crate) fn remove_project(&self, id: &ProjectId) -> Result<(), Failure> {
        self.write(|transaction| {
            let memories = transaction.query_row(
                "SELECT count(*) FROM project_scopes WHERE project = ?1",
                [id.as_str()],
                |row| row.get(0),
            )?;
            if memories > 0 {
                return Err(in_use(id, memories).into());
            }
            let removed =
                transaction.execute("DELETE FROM projects WHERE id = ?1", [id.as_str()])?;
            if removed == 0 {
                return Err(unknown(id).into());
            }
            Ok(())
        })
    }
}

/// Reads a Project Id from a column.
pub(super) fn id(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<ProjectId> {
    ProjectId::try_from(row.get::<_, String>(column)?).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
    })
}

/// Refuses a Project that is not registered, with the command that registers it.
pub(super) fn check_registered(transaction: &Transaction<'_>, id: &ProjectId) -> Result<(), Abort> {
    let registered = transaction
        .prepare_cached("SELECT 1 FROM projects WHERE id = ?1")?
        .exists([id.as_str()])?;
    if registered {
        Ok(())
    } else {
        Err(unknown(id)
            .hint(format!("forge-memory project add {id}"))
            .into())
    }
}

fn in_use(id: &ProjectId, memories: i64) -> Failure {
    let message = if memories == 1 {
        format!("1 Memory names Project {id} in its Project Scope. Edit or remove it first.")
    } else {
        format!(
            "{memories} Memories name Project {id} in their Project Scope. Edit or remove them first."
        )
    };
    Failure::new(Word::ProjectHasMemories, message)
        .hint(format!("forge-memory list --project {id}"))
}

fn unknown(id: &ProjectId) -> Failure {
    Failure::new(
        Word::UnknownProject,
        format!("no Project {id} is registered in forge-memory."),
    )
}
