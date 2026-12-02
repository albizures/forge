//! Lifecycle moves. Only unfinished direct prerequisites and an Open parent Spec refuse
//! `start`, only unfinished children refuse `done`, and only a Done parent refuses
//! reopening a Done Record. Nothing else is read.
use super::{
    SqliteProjectRepository, dependencies_not_done_error, insert_update, load_record,
    record_or_transition_error, storage_error, unfinished_prerequisite_ids,
};
use forge_app::{Readiness, Record, RecordStatus, RecordType, RecordUpdateKind, RegistrationError};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

fn parent(c: &Connection, id: u64) -> Result<Option<Record>, RegistrationError> {
    let parent: Option<i64> = c
        .query_row(
            "SELECT parent_id FROM record_relationships WHERE child_id = ?1 AND kind = 'parent-child'",
            [id.cast_signed()],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    parent
        .map(|p| load_record(c, p.cast_unsigned()))
        .transpose()
}

/// The one rule for "may start", read by `start` in its writer transaction and by `ready`:
/// every direct prerequisite is Done and the parent Spec, if any, is not Open.
pub(super) fn readiness(c: &Connection, id: u64) -> Result<Readiness, RegistrationError> {
    let open_parent_spec = parent(c, id)?
        .filter(|p| p.record_type == RecordType::Spec && p.status == RecordStatus::Open)
        .map(|p| p.id);
    Ok(Readiness {
        blocked_by: unfinished_prerequisite_ids(c, id)?,
        open_parent_spec,
    })
}

impl SqliteProjectRepository {
    fn writer<T>(
        &self,
        id: u64,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, RegistrationError>,
    ) -> Result<T, RegistrationError> {
        let mut c = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "storage lock poisoned"))?;
        // Reserve the writer before reading what may refuse the move.
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        self.ensure_record_workspace(&tx, id)?;
        let result = change(&tx)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub(super) fn start(&self, id: u64) -> Result<Record, RegistrationError> {
        self.writer(id, |tx| {
            let record = load_record(tx, id)?;
            if record.status != RecordStatus::Open {
                return record_or_transition_error(tx, id);
            }
            let readiness = readiness(tx, id)?;
            if !readiness.blocked_by.is_empty() {
                return Err(dependencies_not_done_error(&readiness.blocked_by));
            }
            if let Some(spec) = readiness.open_parent_spec {
                return Err(RegistrationError::new(
                    "parent-spec-open",
                    format!("Spec {spec} is Open, so its plan is a draft; start the Spec first"),
                ));
            }
            tx.execute(
                "UPDATE records SET status = 'in_progress' WHERE id = ?1",
                [id.cast_signed()],
            )
            .map_err(storage_error)?;
            insert_update(
                tx,
                id,
                RecordUpdateKind::StatusTransition {
                    from: RecordStatus::Open,
                    to: RecordStatus::InProgress,
                },
            )?;
            load_record(tx, id)
        })
    }

    pub(super) fn complete(
        &self,
        id: u64,
        resolution: Option<&str>,
    ) -> Result<Record, RegistrationError> {
        self.writer(id, |tx| {
            let record = load_record(tx, id)?;
            if record.status == RecordStatus::Done {
                return record_or_transition_error(tx, id);
            }
            let unfinished_child: Option<i64> = tx
                .query_row(
                    "SELECT child.id FROM record_relationships relationship JOIN records child ON child.id = relationship.child_id WHERE relationship.parent_id = ?1 AND relationship.kind = 'parent-child' AND child.status != 'done' ORDER BY child.id LIMIT 1",
                    [id.cast_signed()],
                    |row| row.get(0),
                )
                .optional()
                .map_err(storage_error)?;
            if let Some(child) = unfinished_child {
                return Err(RegistrationError::new(
                    "children-not-done",
                    format!(
                        "all child Records must be Done before completing a parent; Record {child} is not"
                    ),
                ));
            }
            if record.status == RecordStatus::Open
                && resolution.is_none_or(|r| r.trim().is_empty())
            {
                return Err(RegistrationError::new(
                    "resolution-required",
                    "completing an Open Record requires a nonblank resolution (--message) saying why no work was started",
                ));
            }
            tx.execute(
                "UPDATE records SET status = 'done', completion_resolution = ?1 WHERE id = ?2",
                params![resolution, id.cast_signed()],
            )
            .map_err(storage_error)?;
            insert_update(
                tx,
                id,
                RecordUpdateKind::StatusTransition {
                    from: record.status,
                    to: RecordStatus::Done,
                },
            )?;
            load_record(tx, id)
        })
    }

    pub(super) fn reopen(&self, id: u64, message: &str) -> Result<Record, RegistrationError> {
        self.writer(id, |tx| {
            let record = load_record(tx, id)?;
            if record.status == RecordStatus::Open {
                return record_or_transition_error(tx, id);
            }
            if record.status == RecordStatus::Done
                && let Some(parent) = parent(tx, id)?
                && parent.status == RecordStatus::Done
            {
                return Err(RegistrationError::new(
                    "parent-done",
                    format!(
                        "Record {} is Done, and a Done parent never has an unfinished child; reopen the parent first",
                        parent.id
                    ),
                ));
            }
            tx.execute(
                "UPDATE records SET status = 'open', completion_resolution = NULL WHERE id = ?1",
                [id.cast_signed()],
            )
            .map_err(storage_error)?;
            insert_update(
                tx,
                id,
                RecordUpdateKind::Reopened {
                    from: record.status,
                    message: message.into(),
                    previous_resolution: record.completion_resolution,
                },
            )?;
            load_record(tx, id)
        })
    }
}
