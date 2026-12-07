//! Read-only history of forced completions. Forced completion itself is gone; past
//! ones still show with their Record.
use super::storage_error;
use forge_records_app::RegistrationError;
use forge_records_app::completion::ForcedCompletion;
use rusqlite::{Connection, OptionalExtension};

pub(super) fn schema(c: &Connection) -> Result<(), RegistrationError> {
    c.execute_batch(include_str!("schema/forced_completions.sql"))
        .map_err(storage_error)
}

pub(super) fn load(c: &Connection, id: u64) -> Result<Option<ForcedCompletion>, RegistrationError> {
    c.query_row("SELECT update_id, actor, resolution, bypassed_gates_json FROM forced_completions WHERE record_id = ?1", [id.cast_signed()], |r| {
        let json: String = r.get(3)?;
        Ok((r.get::<_, i64>(0)?.cast_unsigned(), r.get::<_, String>(1)?, r.get::<_, String>(2)?, json))
    }).optional().map_err(storage_error)?.map(|(update_id, actor, resolution, json)| {
        Ok(ForcedCompletion { update_id, actor, resolution, bypassed_gates: serde_json::from_str(&json).map_err(|e| RegistrationError::new("storage", e.to_string()))? })
    }).transpose()
}
