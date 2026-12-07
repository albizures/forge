use super::{SqliteProjectRepository, storage_error};
use forge_records_app::{RegistrationError, Workspace, WorkspaceRepository};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::{Path, PathBuf};

fn row_workspace(row: &rusqlite::Row<'_>) -> rusqlite::Result<Workspace> {
    Ok(Workspace {
        id: row.get(0)?,
        name: row.get(1)?,
        root: PathBuf::from(row.get::<_, String>(2)?),
    })
}
pub(super) fn get(connection: &Connection, id: &str) -> Result<Workspace, RegistrationError> {
    connection
        .query_row(
            "SELECT id, name, root FROM workspaces WHERE id = ?1",
            [id],
            row_workspace,
        )
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| {
            RegistrationError::new(
                "workspace-not-found",
                format!("Workspace '{id}' is not registered; use forge-records workspace list"),
            )
        })
}
fn validate_name(name: &str) -> Result<(), RegistrationError> {
    if name.trim().is_empty() {
        return Err(RegistrationError::new(
            "invalid-workspace-name",
            "Workspace display name must not be blank",
        ));
    }
    Ok(())
}

impl WorkspaceRepository for SqliteProjectRepository {
    fn create_workspace(
        &self,
        id: &str,
        name: &str,
        root: &Path,
    ) -> Result<Workspace, RegistrationError> {
        if id.is_empty()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        {
            return Err(RegistrationError::new(
                "invalid-workspace-id",
                "Workspace ID must contain only ASCII letters, digits, hyphens or underscores",
            ));
        }
        validate_name(name)?;
        let root = root.canonicalize().map_err(|_| {
            RegistrationError::new(
                "invalid-workspace-root",
                "Workspace root must be an existing, resolvable directory",
            )
        })?;
        if !root.is_dir() {
            return Err(RegistrationError::new(
                "invalid-workspace-root",
                "Workspace root must be a directory",
            ));
        }
        forge_records_app::refuse_forge_folder(&root, "Workspace root")?;
        let root_text = root.to_str().ok_or_else(|| {
            RegistrationError::new("invalid-workspace-root", "Workspace root must be UTF-8")
        })?;
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Workspace storage lock is poisoned"))?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        {
            let mut statement = transaction
                .prepare("SELECT id, name, root FROM workspaces")
                .map_err(storage_error)?;
            let existing = statement
                .query_map([], row_workspace)
                .map_err(storage_error)?;
            for workspace in existing {
                let workspace = workspace.map_err(storage_error)?;
                if workspace.id == id {
                    return Err(RegistrationError::new(
                        "workspace-id-taken",
                        "Workspace ID is already registered",
                    ));
                }
                if root.starts_with(&workspace.root) || workspace.root.starts_with(&root) {
                    return Err(RegistrationError::new(
                        "workspace-root-overlap",
                        format!("Workspace root overlaps Workspace '{}'", workspace.id),
                    ));
                }
            }
        }
        transaction
            .execute(
                "INSERT INTO workspaces(id, name, root) VALUES (?1, ?2, ?3)",
                params![id, name, root_text],
            )
            .map_err(storage_error)?;
        transaction.commit().map_err(storage_error)?;
        Ok(Workspace {
            id: id.into(),
            name: name.into(),
            root,
        })
    }
    fn workspace(&self, id: &str) -> Result<Workspace, RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Workspace storage lock is poisoned"))?;
        get(&connection, id)
    }
    fn workspaces(&self) -> Result<Vec<Workspace>, RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Workspace storage lock is poisoned"))?;
        let mut statement = connection
            .prepare("SELECT id, name, root FROM workspaces ORDER BY id")
            .map_err(storage_error)?;
        statement
            .query_map([], row_workspace)
            .map_err(storage_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_error)
    }
    fn rename_workspace(&self, id: &str, name: &str) -> Result<Workspace, RegistrationError> {
        validate_name(name)?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Workspace storage lock is poisoned"))?;
        let mut workspace = get(&connection, id)?;
        connection
            .execute(
                "UPDATE workspaces SET name = ?2 WHERE id = ?1",
                params![id, name],
            )
            .map_err(storage_error)?;
        workspace.name = name.into();
        Ok(workspace)
    }
    fn remove_workspace(&self, id: &str) -> Result<(), RegistrationError> {
        let mut connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Workspace storage lock is poisoned"))?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        get(&transaction, id)?;
        for table in ["projects", "records"] {
            let count: i64 = transaction
                .query_row(
                    &format!("SELECT count(*) FROM {table} WHERE workspace_id = ?1"),
                    [id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if count != 0 {
                return Err(RegistrationError::new(
                    "workspace-not-empty",
                    format!("Workspace retains {table}; only empty Workspaces can be removed"),
                ));
            }
        }
        transaction
            .execute("DELETE FROM workspaces WHERE id = ?1", [id])
            .map_err(storage_error)?;
        transaction.commit().map_err(storage_error)
    }
}
