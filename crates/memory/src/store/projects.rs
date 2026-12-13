//! Registered Projects.
use super::Store;
use crate::{
    failure::{Failure, Word},
    ids::ProjectId,
};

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

    /// Removes a Project, refused with `unknown-project` when it is not registered.
    pub(crate) fn remove_project(&self, id: &ProjectId) -> Result<(), Failure> {
        self.write(|transaction| {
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
fn id(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<ProjectId> {
    ProjectId::try_from(row.get::<_, String>(column)?).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
    })
}

fn unknown(id: &ProjectId) -> Failure {
    Failure::new(
        Word::UnknownProject,
        format!("no Project {id} is registered in forge-memory."),
    )
}
