//! Durable Record ownership. A scoped handle is request-local, never a saved default.
use super::{SqliteProjectRepository, storage_error, validate_projects};
use forge_records_app::RegistrationError;
use rusqlite::{Connection, OptionalExtension};

pub(super) fn owner(connection: &Connection, id: u64) -> Result<String, RegistrationError> {
    connection
        .query_row(
            "SELECT workspace_id FROM records WHERE id = ?1",
            [id.cast_signed()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| {
            RegistrationError::new("record-not-found", format!("Record {id} does not exist"))
        })
}

pub(super) fn creation_workspace(
    connection: &Connection,
    selected: Option<&str>,
    projects: &[String],
) -> Result<String, RegistrationError> {
    validate_projects(connection, projects)?;
    let scoped_owner = projects
        .first()
        .map(|project| {
            connection
                .query_row(
                    "SELECT workspace_id FROM projects WHERE slug = ?1",
                    [project],
                    |row| row.get::<_, String>(0),
                )
                .map_err(storage_error)
        })
        .transpose()?;
    if let Some(selected) = selected {
        super::workspaces::get(connection, selected)?;
        if scoped_owner
            .as_deref()
            .is_some_and(|owner| owner != selected)
        {
            return Err(cross_workspace());
        }
        return Ok(selected.into());
    }
    scoped_owner.ok_or_else(|| {
        RegistrationError::new(
            "workspace-selection-required",
            "select a Workspace explicitly before opening a Projectless Record",
        )
    })
}

pub(super) fn attach_initiative(
    connection: &Connection,
    member: &forge_records_app::Record,
    initiative: &forge_records_app::Record,
) -> Result<(), RegistrationError> {
    if initiative.record_type != forge_records_app::RecordType::Initiative
        || !matches!(
            member.record_type,
            forge_records_app::RecordType::Spec | forge_records_app::RecordType::Wayfinder
        )
    {
        return Err(RegistrationError::new(
            "invalid-relationship",
            "Initiative membership attaches a Spec or Wayfinder to an Initiative",
        ));
    }
    connection
        .execute(
            "INSERT INTO record_relationships (from_id, to_id, kind) VALUES (?1, ?2, 'initiative')",
            rusqlite::params![member.id.cast_signed(), initiative.id.cast_signed()],
        )
        .map_err(|error| {
            if matches!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::ConstraintViolation)
            ) {
                RegistrationError::new(
                    "initiative-already-attached",
                    "Record already belongs to an Initiative; detach it before attaching another",
                )
            } else {
                storage_error(error)
            }
        })?;
    Ok(())
}

pub(super) fn same_workspace(
    connection: &Connection,
    from: u64,
    to: u64,
) -> Result<(), RegistrationError> {
    if owner(connection, from)? != owner(connection, to)? {
        return Err(cross_workspace());
    }
    Ok(())
}

pub(super) fn cross_workspace() -> RegistrationError {
    RegistrationError::new(
        "cross-workspace-record",
        "Record and relationship participants must belong to the selected Workspace",
    )
}

impl SqliteProjectRepository {
    /// Selects a request-local Record boundary while sharing the same durable store.
    ///
    /// # Errors
    /// Returns a validation or storage error when the Workspace does not exist.
    pub fn in_record_workspace(&self, workspace: &str) -> Result<Self, RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Record storage lock is poisoned"))?;
        super::workspaces::get(&connection, workspace)?;
        Ok(Self {
            connection: self.connection.clone(),
            record_workspace: Some(workspace.into()),
        })
    }

    /// Returns immutable ownership, enforcing this handle's selection if present.
    ///
    /// # Errors
    /// Returns an error when the Record is missing or belongs to another Workspace.
    pub fn record_workspace(&self, id: u64) -> Result<String, RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Record storage lock is poisoned"))?;
        self.ensure_record_workspace(&connection, id)?;
        owner(&connection, id)
    }

    pub(super) fn ensure_record_workspace(
        &self,
        connection: &Connection,
        id: u64,
    ) -> Result<(), RegistrationError> {
        let owner = owner(connection, id)?;
        if self
            .record_workspace
            .as_deref()
            .is_some_and(|selected| selected != owner)
        {
            return Err(cross_workspace());
        }
        Ok(())
    }
}
