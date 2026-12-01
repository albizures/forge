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
}
