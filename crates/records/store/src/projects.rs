//! Projects, and Project Scope's references to them. A Project's identity is its Workspace and
//! Slug, which Project Scope rows carry; Project References cross the boundary as text.
use super::{SqliteStore, storage_error};
use forge_records_app::{Added, Project, ProjectReference, ProjectRepository, RegistrationError};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

fn row_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        workspace_id: row.get(0)?,
        slug: row.get(1)?,
        remote_url: row.get(2)?,
    })
}

fn not_found(reference: &ProjectReference) -> RegistrationError {
    RegistrationError::new(
        "project-not-found",
        format!(
            "Project `{}` is not registered; use forge-records project list",
            reference.qualified()
        ),
    )
}

pub(super) fn get(
    connection: &Connection,
    reference: &ProjectReference,
) -> Result<Project, RegistrationError> {
    connection
        .query_row(
            "SELECT workspace_id, slug, remote_url FROM projects WHERE workspace_id = ?1 AND slug = ?2",
            params![reference.workspace_id, reference.slug],
            row_project,
        )
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| not_found(reference))
}

/// Puts the Project that `reference` names into a Record's Project Scope.
pub(super) fn add_to_scope(
    connection: &Connection,
    record: u64,
    reference: &str,
) -> Result<(), RegistrationError> {
    let reference = ProjectReference::parse(reference)?;
    connection
        .execute(
            "INSERT INTO record_projects (record_id, workspace_id, project_slug) VALUES (?1, ?2, ?3)",
            params![record.cast_signed(), reference.workspace_id, reference.slug],
        )
        .map_err(storage_error)?;
    Ok(())
}

/// The Project References in a Record's Project Scope, in order.
pub(super) fn scope(
    connection: &Connection,
    record: u64,
) -> Result<Vec<String>, RegistrationError> {
    connection
        .prepare(
            "SELECT workspace_id || '/' || project_slug AS reference FROM record_projects WHERE record_id = ?1 ORDER BY reference",
        )
        .map_err(storage_error)?
        .query_map([record.cast_signed()], |row| row.get(0))
        .map_err(storage_error)?
        .collect::<Result<_, _>>()
        .map_err(storage_error)
}

impl ProjectRepository for SqliteStore {
    fn project(&self, reference: &ProjectReference) -> Result<Project, RegistrationError> {
        let connection = self.lock()?;
        get(&connection, reference)
    }

    fn add_project(&self, project: &Project) -> Result<Added<Project>, RegistrationError> {
        forge_records_app::check_slug(&project.slug)?;
        self.immediate_writer(|transaction| {
            super::workspaces::get(transaction, &project.workspace_id)?;
            let existing = get(
                transaction,
                &ProjectReference {
                    workspace_id: project.workspace_id.clone(),
                    slug: project.slug.clone(),
                },
            );
            match existing {
                Ok(existing) if existing == *project => {
                    return Ok(Added {
                        item: existing,
                        added: false,
                    });
                }
                Ok(_) => {
                    return Err(RegistrationError::new(
                        "project-exists",
                        format!(
                            "Project `{}` is already registered with a different Remote URL (or none); Slugs are unique in a Workspace",
                            project.reference()
                        ),
                    ));
                }
                Err(error) if error.code == "project-not-found" => {}
                Err(error) => return Err(error),
            }
            transaction
                .execute(
                    "INSERT INTO projects (workspace_id, slug, remote_url) VALUES (?1, ?2, ?3)",
                    params![project.workspace_id, project.slug, project.remote_url],
                )
                .map_err(|error| {
                    if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) {
                        RegistrationError::new(
                            "project-exists",
                            format!(
                                "Project `{}` is already registered; Slugs are unique in a Workspace",
                                project.reference()
                            ),
                        )
                    } else {
                        storage_error(error)
                    }
                })?;
            Ok(Added {
                item: project.clone(),
                added: true,
            })
        })
    }

    fn projects(&self, workspace: &str) -> Result<Vec<Project>, RegistrationError> {
        let connection = self.lock()?;
        connection
            .prepare(
                "SELECT workspace_id, slug, remote_url FROM projects WHERE workspace_id = ?1 ORDER BY slug",
            )
            .map_err(storage_error)?
            .query_map([workspace], row_project)
            .map_err(storage_error)?
            .collect::<Result<_, _>>()
            .map_err(storage_error)
    }

    fn set_remote_url(
        &self,
        reference: &ProjectReference,
        remote_url: Option<&str>,
    ) -> Result<Project, RegistrationError> {
        self.immediate_writer(|transaction| {
            let mut project = get(transaction, reference)?;
            transaction
                .execute(
                    "UPDATE projects SET remote_url = ?3 WHERE workspace_id = ?1 AND slug = ?2",
                    params![reference.workspace_id, reference.slug, remote_url],
                )
                .map_err(storage_error)?;
            project.remote_url = remote_url.map(Into::into);
            Ok(project)
        })
    }

    fn remove_project(&self, reference: &ProjectReference) -> Result<(), RegistrationError> {
        // The guard and the removal share one transaction (TX-1), so no Record can take the
        // Project into its scope between them.
        self.immediate_writer(|transaction| {
            get(transaction, reference)?;
            let user: Option<i64> = transaction
                .query_row(
                    "SELECT min(record_id) FROM record_projects WHERE workspace_id = ?1 AND project_slug = ?2",
                    params![reference.workspace_id, reference.slug],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if let Some(record) = user {
                return Err(RegistrationError::new(
                    "project-in-use",
                    format!(
                        "Project `{}` is in the Project Scope of Record {record}, and a Record's Project Scope never changes; Projects in use stay registered",
                        reference.qualified()
                    ),
                ));
            }
            transaction
                .execute(
                    "DELETE FROM projects WHERE workspace_id = ?1 AND slug = ?2",
                    params![reference.workspace_id, reference.slug],
                )
                .map_err(storage_error)?;
            Ok(())
        })
    }
}
