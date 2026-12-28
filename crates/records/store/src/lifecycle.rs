//! Lifecycle moves. Only unfinished direct prerequisites and an Open parent of a Draft Type
//! refuse `start`, only unfinished children refuse `done`, and only a Done parent refuses
//! reopening a Done Record. Nothing else is read.
use super::{
    SqliteStore, dependencies_not_done_error, insert_update, load_record,
    record_or_transition_error, schemes::Schemes, storage_error, unfinished_prerequisites,
};
use forge_records_app::{
    DraftParent, Readiness, Record, RecordStatus, RecordUpdateKind, RegistrationError,
};
use rusqlite::{Connection, OptionalExtension, params};

fn parent(c: &Connection, schemes: &Schemes, id: u64) -> Result<Option<Record>, RegistrationError> {
    let parent: Option<i64> = c
        .query_row(
            "SELECT to_id FROM record_relationships WHERE from_id = ?1 AND behaviour = 'tree'",
            [id.cast_signed()],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    parent
        .map(|p| load_record(c, schemes, p.cast_unsigned()))
        .transpose()
}

/// The one rule for "may start", read by `start` in its writer transaction and by `ready`:
/// every direct prerequisite is Done, and the parent, if its type is a Draft Type in its own
/// Scheme Version, is not Open.
pub(super) fn readiness(
    c: &Connection,
    schemes: &Schemes,
    id: u64,
) -> Result<Readiness, RegistrationError> {
    let open_draft_parent = parent(c, schemes, id)?
        .filter(|p| p.declared_type.draft() && p.status == RecordStatus::Open)
        .map(|p| DraftParent {
            id: p.id,
            record_type: p.record_type,
        });
    Ok(Readiness {
        unfinished_prerequisites: unfinished_prerequisites(c, id)?,
        open_draft_parent,
    })
}

impl SqliteStore {
    pub(super) fn start(&self, id: u64) -> Result<Record, RegistrationError> {
        self.immediate_writer(|tx| {
            let record = load_record(tx, &self.schemes, id)?;
            if record.status != RecordStatus::Open {
                return record_or_transition_error(tx, &self.schemes, id);
            }
            let readiness = readiness(tx, &self.schemes, id)?;
            if !readiness.unfinished_prerequisites.is_empty() {
                return Err(dependencies_not_done_error(
                    &readiness.unfinished_prerequisites,
                ));
            }
            if let Some(parent) = readiness.open_draft_parent {
                return Err(RegistrationError::new(
                    "parent-draft-open",
                    format!(
                        "{} {} is a Draft Type and still Open; start it first",
                        parent.record_type, parent.id
                    ),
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
            load_record(tx, &self.schemes, id)
        })
    }

    pub(super) fn complete(
        &self,
        id: u64,
        resolution: Option<&str>,
    ) -> Result<Record, RegistrationError> {
        self.immediate_writer(|tx| {
            let record = load_record(tx, &self.schemes, id)?;
            if record.status == RecordStatus::Done {
                return record_or_transition_error(tx, &self.schemes, id);
            }
            let unfinished_child: Option<i64> = tx
                .query_row(
                    "SELECT child.id FROM record_relationships relationship JOIN records child ON child.id = relationship.from_id WHERE relationship.to_id = ?1 AND relationship.behaviour = 'tree' AND child.status != 'done' ORDER BY child.id LIMIT 1",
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
            load_record(tx, &self.schemes, id)
        })
    }

    pub(super) fn reopen(&self, id: u64, message: &str) -> Result<Record, RegistrationError> {
        self.immediate_writer(|tx| {
            let record = load_record(tx, &self.schemes, id)?;
            if record.status == RecordStatus::Open {
                return record_or_transition_error(tx, &self.schemes, id);
            }
            if record.status == RecordStatus::Done
                && let Some(parent) = parent(tx, &self.schemes, id)?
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
            load_record(tx, &self.schemes, id)
        })
    }
}
