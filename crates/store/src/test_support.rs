//! Test-only fixture support. Compiled only for this crate's own tests and under the
//! `test-support` feature, which only dev-dependencies enable.
use super::{SqliteProjectRepository, load_record, storage_error};
use forge_app::{ExecutionMode, Record, RegistrationError};
use rusqlite::params;

impl SqliteProjectRepository {
    /// Writes a Record's stored Execution Mode directly, whatever mode it already has.
    ///
    /// Fixtures use this to state the mode they need instead of relying on the one a new
    /// Task gets. It applies no policy and writes no Record Update; the product operation is
    /// [`forge_app::RecordRepository::set_record_execution_mode`].
    ///
    /// # Errors
    ///
    /// Returns an error when the Record does not exist or storage fails.
    pub fn set_stored_execution_mode(
        &self,
        id: u64,
        mode: ExecutionMode,
    ) -> Result<Record, RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "storage lock poisoned"))?;
        connection
            .execute(
                "UPDATE records SET execution_mode = ?2 WHERE id = ?1",
                params![id.cast_signed(), mode.as_str()],
            )
            .map_err(storage_error)?;
        load_record(&connection, id)
    }

    /// Inserts the revision 1 Agent Profiles that older Forge versions seeded on every open.
    ///
    /// Opening a store seeds nothing now; fixtures that model historical Assignments or
    /// pinned Checks call this to recreate the rows those reference. Existing rows are kept.
    ///
    /// # Errors
    ///
    /// Returns an error when storage fails.
    pub fn insert_legacy_agent_profiles(&self) -> Result<(), RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "storage lock poisoned"))?;
        for (record_type, prompt_template) in [
            ("spec", "agent-dispatch/spec/v1"),
            ("task", "agent-dispatch/task/v1"),
            ("grilling", "agent-dispatch/grilling/v1"),
        ] {
            connection
                .execute(
                    "INSERT OR IGNORE INTO agent_profiles (record_type, revision, provider, agent_kind, model, prompt_template, retry_limit, retry_backoff_millis, startup_timeout_millis, unknown_state_grace_millis) VALUES (?1, 1, 'herdr', 'pi', 'gpt-5.6-terra', ?2, 3, 1000, 30000, 60000)",
                    params![record_type, prompt_template],
                )
                .map_err(storage_error)?;
        }
        Ok(())
    }

    /// Inserts an open Assignment row as older Forge versions wrote it, with profile revision 1.
    ///
    /// Forge no longer creates Assignments, but stores from schema 20 may hold them and the
    /// remaining ownership guards still read them. Recreates the legacy Agent Profiles first.
    ///
    /// # Errors
    ///
    /// Returns an error when the Record does not exist, it already has an open Assignment, or
    /// storage fails.
    pub fn insert_legacy_agent_assignment(
        &self,
        id: &str,
        record_id: u64,
        project_slug: &str,
    ) -> Result<(), RegistrationError> {
        self.insert_legacy_agent_profiles()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "storage lock poisoned"))?;
        let record = load_record(&connection, record_id)?;
        connection
            .execute(
                "INSERT INTO agent_assignments (id, record_id, project_slug, profile_record_type, profile_revision, attempt_number, claimed_at_millis, state_changed_at_millis, safe_dispatch_generation) VALUES (?1, ?2, ?3, ?4, 1, (SELECT COALESCE(MAX(attempt_number), 0) + 1 FROM agent_assignments WHERE record_id = ?2), 1, 1, 1)",
                params![id, record_id.cast_signed(), project_slug, super::record_type_name(record.record_type)],
            )
            .map_err(storage_error)?;
        Ok(())
    }

    /// Closes a legacy Assignment row with the given stored closure reason.
    ///
    /// # Errors
    ///
    /// Returns an error when the Assignment is absent or already closed, or storage fails.
    pub fn close_legacy_agent_assignment(
        &self,
        id: &str,
        reason: &str,
    ) -> Result<(), RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "storage lock poisoned"))?;
        let closed = connection
            .execute(
                "UPDATE agent_assignments SET closed_at_millis = 2, closure_reason = ?2 WHERE id = ?1 AND closed_at_millis IS NULL",
                params![id, reason],
            )
            .map_err(storage_error)?;
        if closed != 1 {
            return Err(RegistrationError::new(
                "assignment-not-open",
                "Agent Assignment is absent or already closed",
            ));
        }
        Ok(())
    }
}
