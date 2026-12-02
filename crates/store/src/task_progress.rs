//! Durable unattended-work limits. All mutations share the outcome/claim transaction.
use super::storage_error;
use forge_app::RegistrationError;
use rusqlite::Connection;

pub(super) fn schema(c: &Connection) -> Result<(), RegistrationError> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS task_retry_counts (
        check_id INTEGER PRIMARY KEY REFERENCES record_checks(id), interruptions INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS task_progress (
        record_id INTEGER PRIMARY KEY REFERENCES records(id), cycles INTEGER NOT NULL DEFAULT 0,
        baseline TEXT, verified INTEGER NOT NULL DEFAULT 0, baseline_verified INTEGER NOT NULL DEFAULT 0,
        stop_reason TEXT);
        CREATE TABLE IF NOT EXISTS task_progress_resets (
        id INTEGER PRIMARY KEY, record_id INTEGER NOT NULL REFERENCES records(id),
        actor TEXT NOT NULL, message TEXT NOT NULL, created_at_millis INTEGER NOT NULL);") .map_err(storage_error)
}

pub(super) fn state(
    c: &Connection,
    record: u64,
) -> Result<forge_app::outcomes::TaskProgress, RegistrationError> {
    use forge_app::outcomes::{CheckRetries, ProgressReset, TaskProgress};
    use rusqlite::OptionalExtension;
    let mut state = c.query_row("SELECT cycles, baseline, verified, stop_reason FROM task_progress WHERE record_id = ?1", [record.cast_signed()], |r| {
        Ok((r.get::<_, u32>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?.cast_unsigned(), r.get::<_, Option<String>>(3)?))
    }).optional().map_err(storage_error)?.map(|(cycles, baseline, verified, stop)| -> Result<TaskProgress, RegistrationError> {
        Ok(TaskProgress { remediation_cycles: cycles, baseline: baseline.map(|s| serde_json::from_str(&s)).transpose().map_err(|e| RegistrationError::new("storage", e.to_string()))?, verified_resolutions: verified, stop_reason: stop, ..TaskProgress::default() })
    }).transpose()?.unwrap_or_default();
    state.interrupted_checks = c.prepare("SELECT r.check_id, r.interruptions FROM task_retry_counts r JOIN record_checks c ON c.id = r.check_id WHERE c.record_id = ?1 ORDER BY c.position").map_err(storage_error)?.query_map([record.cast_signed()], |r| Ok(CheckRetries { check_id: r.get::<_, i64>(0)?.cast_unsigned(), interruptions: r.get(1)? })).map_err(storage_error)?.collect::<Result<_, _>>().map_err(storage_error)?;
    state.resets = c.prepare("SELECT actor, message, created_at_millis FROM task_progress_resets WHERE record_id = ?1 ORDER BY id DESC LIMIT 20").map_err(storage_error)?.query_map([record.cast_signed()], |r| Ok(ProgressReset { actor: r.get(0)?, message: r.get(1)?, created_at_millis: r.get::<_, i64>(2)?.cast_unsigned() })).map_err(storage_error)?.collect::<Result<_, _>>().map_err(storage_error)?;
    Ok(state)
}

pub(super) fn passed(c: &Connection, check: u64) -> Result<(), RegistrationError> {
    c.execute(
        "UPDATE task_retry_counts SET interruptions = 0 WHERE check_id = ?1",
        [check.cast_signed()],
    )
    .map_err(storage_error)?;
    Ok(())
}
