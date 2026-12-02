//! The Check attempt bound to an Assignment.
use super::storage_error;
use forge_app::{RegistrationError, outcomes::Attempt};
use rusqlite::{Connection, OptionalExtension};

fn error(code: &'static str, message: &str) -> RegistrationError {
    RegistrationError::new(code, message)
}

pub(super) fn binding(
    c: &Connection,
    assignment: &str,
) -> Result<Option<Attempt>, RegistrationError> {
    let json: Option<String> = c.query_row("SELECT a.attempt_json FROM assignment_check_attempts b JOIN record_attempts a ON a.id = b.attempt_id WHERE b.assignment_id = ?1", [assignment], |r| r.get(0)).optional().map_err(storage_error)?;
    json.map(|json| {
        serde_json::from_str(&json).map_err(|_| error("storage", "invalid Assignment attempt"))
    })
    .transpose()
}
