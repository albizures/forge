//! Projects, and Project Scope's references to them, by Project Id.
use super::{SqliteStore, storage_error};
use forge_records_app::{
    Project, ProjectAdded, ProjectId, ProjectRepository, RegistrationError, project_not_found,
};
use rusqlite::{Connection, OptionalExtension, params, types::Type};

/// A stored Project Id, parsed. Only a valid one is ever written, so another is damage.
pub(super) fn row_id(row: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<ProjectId> {
    row.get::<_, String>(at)?
        .parse()
        .map_err(|error: RegistrationError| {
            rusqlite::Error::FromSqlConversionFailure(at, Type::Text, error.message.into())
        })
}

fn row_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row_id(row, 0)?,
        remote_url: row.get(1)?,
    })
}

fn find(connection: &Connection, id: &ProjectId) -> Result<Option<Project>, RegistrationError> {
    connection
        .query_row(
            "SELECT id, remote_url FROM projects WHERE id = ?1",
            [id.as_str()],
            row_project,
        )
        .optional()
        .map_err(storage_error)
}

/// Whether a Project with this id is registered.
pub(super) fn exists(connection: &Connection, id: &ProjectId) -> Result<bool, RegistrationError> {
    Ok(find(connection, id)?.is_some())
}

/// The Project with this id, or `project-not-found`.
pub(super) fn get(connection: &Connection, id: &ProjectId) -> Result<Project, RegistrationError> {
    find(connection, id)?.ok_or_else(|| project_not_found(id))
}

/// Puts a Project into a Record's Project Scope.
pub(super) fn add_to_scope(
    connection: &Connection,
    record: u64,
    project: &ProjectId,
) -> Result<(), RegistrationError> {
    connection
        .execute(
            "INSERT INTO record_projects (record_id, project_id) VALUES (?1, ?2)",
            params![record.cast_signed(), project.as_str()],
        )
        .map_err(storage_error)?;
    Ok(())
}

/// Takes a Project out of a Record's Project Scope.
pub(super) fn remove_from_scope(
    connection: &Connection,
    record: u64,
    project: &ProjectId,
) -> Result<(), RegistrationError> {
    connection
        .execute(
            "DELETE FROM record_projects WHERE record_id = ?1 AND project_id = ?2",
            params![record.cast_signed(), project.as_str()],
        )
        .map_err(storage_error)?;
    Ok(())
}

/// The Project Ids in a Record's Project Scope, in order.
pub(super) fn scope(
    connection: &Connection,
    record: u64,
) -> Result<Vec<ProjectId>, RegistrationError> {
    connection
        .prepare("SELECT project_id FROM record_projects WHERE record_id = ?1 ORDER BY project_id")
        .map_err(storage_error)?
        .query_map([record.cast_signed()], |row| row_id(row, 0))
        .map_err(storage_error)?
        .collect::<Result<_, _>>()
        .map_err(storage_error)
}

impl ProjectRepository for SqliteStore {
    fn add_project(&self, project: &Project) -> Result<ProjectAdded, RegistrationError> {
        // The transaction holds the writer, so the id cannot be taken between the two.
        self.immediate_writer(|transaction| {
            let added = match find(transaction, &project.id)? {
                Some(existing) if existing == *project => false,
                Some(_) => {
                    return Err(RegistrationError::new(
                        "project-exists",
                        format!(
                            "Project `{}` is already registered with a different Remote URL (or none)",
                            project.id
                        ),
                    ));
                }
                None => {
                    transaction
                        .execute(
                            "INSERT INTO projects (id, remote_url) VALUES (?1, ?2)",
                            params![project.id.as_str(), project.remote_url],
                        )
                        .map_err(storage_error)?;
                    true
                }
            };
            Ok(ProjectAdded {
                project: project.clone(),
                added,
            })
        })
    }

    fn projects(&self) -> Result<Vec<Project>, RegistrationError> {
        let connection = self.lock()?;
        connection
            .prepare("SELECT id, remote_url FROM projects ORDER BY id")
            .map_err(storage_error)?
            .query_map([], row_project)
            .map_err(storage_error)?
            .collect::<Result<_, _>>()
            .map_err(storage_error)
    }

    fn set_remote_url(
        &self,
        id: &ProjectId,
        remote_url: Option<&str>,
    ) -> Result<Project, RegistrationError> {
        self.immediate_writer(|transaction| {
            let mut project = get(transaction, id)?;
            transaction
                .execute(
                    "UPDATE projects SET remote_url = ?2 WHERE id = ?1",
                    params![id.as_str(), remote_url],
                )
                .map_err(storage_error)?;
            project.remote_url = remote_url.map(Into::into);
            Ok(project)
        })
    }

    fn remove_project(&self, id: &ProjectId) -> Result<(), RegistrationError> {
        // The guard and the removal share one transaction (TX-1), so no Record can take the
        // Project into its scope between them.
        self.immediate_writer(|transaction| {
            get(transaction, id)?;
            let user: Option<i64> = transaction
                .query_row(
                    "SELECT min(record_id) FROM record_projects WHERE project_id = ?1",
                    [id.as_str()],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if let Some(record) = user {
                return Err(RegistrationError::new(
                    "project-in-use",
                    format!(
                        "Project `{id}` is in the Project Scope of Record {record}; a Project stays registered while any Record has it"
                    ),
                ));
            }
            transaction
                .execute("DELETE FROM projects WHERE id = ?1", [id.as_str()])
                .map_err(storage_error)?;
            Ok(())
        })
    }
}
