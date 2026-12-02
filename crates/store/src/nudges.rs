//! Assignment Nudge tables kept in the schema 20 contract; nothing reads or writes them.
use super::storage_error;
use forge_app::RegistrationError;
use rusqlite::Connection;

pub(super) fn schema(c: &Connection) -> Result<(), RegistrationError> {
    c.execute_batch(include_str!("upgrade/assignment_nudges.sql"))
        .map_err(storage_error)
}
