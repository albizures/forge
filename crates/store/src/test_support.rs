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
}
