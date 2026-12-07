//! Workspaces: an id each, unique and immutable.
use super::{SqliteProjectRepository, storage_error};
use forge_records_app::{RegistrationError, Workspace, WorkspaceRepository};
use rusqlite::{Connection, ErrorCode, OptionalExtension};

pub(super) fn get(connection: &Connection, id: &str) -> Result<Workspace, RegistrationError> {
    connection
        .query_row("SELECT id FROM workspaces WHERE id = ?1", [id], |row| {
            Ok(Workspace { id: row.get(0)? })
        })
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| {
            RegistrationError::new(
                "unknown-workspace",
                format!("Workspace '{id}' is not registered; use forge-records workspace list"),
            )
        })
}

impl WorkspaceRepository for SqliteProjectRepository {
    fn create_workspace(&self, id: &str) -> Result<Workspace, RegistrationError> {
        forge_records_app::check_workspace_id(id)?;
        self.immediate_writer(|transaction| {
            transaction
                .execute("INSERT INTO workspaces (id) VALUES (?1)", [id])
                .map_err(|error| {
                    if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) {
                        RegistrationError::new(
                            "workspace-exists",
                            format!("Workspace '{id}' is already registered"),
                        )
                    } else {
                        storage_error(error)
                    }
                })?;
            Ok(Workspace { id: id.into() })
        })
    }

    fn workspace(&self, id: &str) -> Result<Workspace, RegistrationError> {
        get(&*self.lock()?, id)
    }

    fn workspaces(&self) -> Result<Vec<Workspace>, RegistrationError> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare("SELECT id FROM workspaces ORDER BY id")
            .map_err(storage_error)?;
        statement
            .query_map([], |row| Ok(Workspace { id: row.get(0)? }))
            .map_err(storage_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_error)
    }

    fn remove_workspace(&self, id: &str) -> Result<(), RegistrationError> {
        self.immediate_writer(|transaction| {
            get(transaction, id)?;
            let records: i64 = transaction
                .query_row(
                    "SELECT count(*) FROM records WHERE workspace_id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if records != 0 {
                return Err(RegistrationError::new(
                    "workspace-in-use",
                    format!(
                        "Workspace '{id}' holds {records} Record(s); a Workspace that holds Records is never removed"
                    ),
                ));
            }
            transaction
                .execute("DELETE FROM projects WHERE workspace_id = ?1", [id])
                .map_err(storage_error)?;
            transaction
                .execute("DELETE FROM workspaces WHERE id = ?1", [id])
                .map_err(storage_error)?;
            Ok(())
        })
    }
}
