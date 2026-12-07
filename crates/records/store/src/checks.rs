//! Checks and Findings: optional notes on any Record. Each write logs one Update.
use super::{SqliteProjectRepository, insert_update, load_record, now_millis, storage_error};
use forge_records_app::{
    RecordUpdateKind, RegistrationError,
    checks::{Check, Label, NewCheck, Verdict},
    findings::{Finding, FindingAction, FindingActivity, FindingNote, FindingState},
};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) fn schema(c: &Connection) -> Result<(), RegistrationError> {
    c.execute_batch(include_str!("schema/notes.sql"))
        .map_err(storage_error)
}

fn labels(text: &str) -> rusqlite::Result<Vec<Label>> {
    serde_json::from_str(text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn invalid(what: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        format!("unknown {what} {value:?}").into(),
    )
}

pub(super) const CHECK_COLUMNS: &str = "id, record_id, name, verdict, message, author, created_at_millis, labels, invalidated, migrated";

pub(super) fn check(row: &rusqlite::Row<'_>) -> rusqlite::Result<Check> {
    let verdict: String = row.get(3)?;
    Ok(Check {
        id: row.get::<_, i64>(0)?.cast_unsigned(),
        record_id: row.get::<_, i64>(1)?.cast_unsigned(),
        name: row.get(2)?,
        verdict: Verdict::from_name(&verdict).ok_or_else(|| invalid("verdict", &verdict))?,
        message: row.get(4)?,
        author: row.get(5)?,
        created_at_millis: row.get::<_, i64>(6)?.cast_unsigned(),
        labels: labels(&row.get::<_, String>(7)?)?,
        invalidated: row.get(8)?,
        migrated: row.get(9)?,
    })
}

pub(super) const ACTIVITY_COLUMNS: &str =
    "id, finding_id, action, message, author, created_at_millis, labels";

pub(super) fn activity(row: &rusqlite::Row<'_>) -> rusqlite::Result<FindingActivity> {
    let action: String = row.get(2)?;
    Ok(FindingActivity {
        id: row.get::<_, i64>(0)?.cast_unsigned(),
        finding_id: row.get::<_, i64>(1)?.cast_unsigned(),
        action: FindingAction::from_name(&action)
            .ok_or_else(|| invalid("Finding action", &action))?,
        message: row.get(3)?,
        author: row.get(4)?,
        created_at_millis: row.get::<_, i64>(5)?.cast_unsigned(),
        labels: labels(&row.get::<_, String>(6)?)?,
    })
}

/// A list of Checks of one Record, newest first.
pub(super) fn record_checks(c: &Connection, record: u64) -> Result<Vec<Check>, RegistrationError> {
    c.prepare(&format!(
        "SELECT {CHECK_COLUMNS} FROM checks WHERE record_id = ?1 ORDER BY id DESC"
    ))
    .map_err(storage_error)?
    .query_map([record.cast_signed()], check)
    .map_err(storage_error)?
    .collect::<Result<_, _>>()
    .map_err(storage_error)
}

/// One Finding with its activities, newest first. Its text, author and time are those
/// of its first activity.
pub(super) fn load_finding(c: &Connection, id: u64) -> Result<Finding, RegistrationError> {
    let (record_id, state, finding_labels, migrated) = c
        .query_row(
            "SELECT record_id, state, labels, migrated FROM findings WHERE id = ?1",
            [id.cast_signed()],
            |r| {
                let state: String = r.get(1)?;
                Ok((
                    r.get::<_, i64>(0)?.cast_unsigned(),
                    FindingState::from_name(&state)
                        .ok_or_else(|| invalid("Finding state", &state))?,
                    labels(&r.get::<_, String>(2)?)?,
                    r.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| RegistrationError::new("finding-not-found", "Finding does not exist"))?;
    let activities: Vec<FindingActivity> = c
        .prepare(&format!(
            "SELECT {ACTIVITY_COLUMNS} FROM finding_activities WHERE finding_id = ?1 ORDER BY id DESC"
        ))
        .map_err(storage_error)?
        .query_map([id.cast_signed()], activity)
        .map_err(storage_error)?
        .collect::<Result<_, _>>()
        .map_err(storage_error)?;
    let first = activities.last().ok_or_else(|| {
        RegistrationError::new("storage", format!("Finding {id} has no activity"))
    })?;
    Ok(Finding {
        id,
        record_id,
        state,
        message: first.message.clone(),
        author: first.author.clone(),
        created_at_millis: first.created_at_millis,
        labels: finding_labels,
        migrated,
        activities,
    })
}

/// The Findings of one Record, newest first.
pub(super) fn record_findings(
    c: &Connection,
    record: u64,
) -> Result<Vec<Finding>, RegistrationError> {
    let ids = c
        .prepare("SELECT id FROM findings WHERE record_id = ?1 ORDER BY id DESC")
        .map_err(storage_error)?
        .query_map([record.cast_signed()], |r| r.get::<_, i64>(0))
        .map_err(storage_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_error)?;
    ids.into_iter()
        .map(|id| load_finding(c, id.cast_unsigned()))
        .collect()
}

fn activity_insert(
    c: &Connection,
    finding: u64,
    action: FindingAction,
    note: &FindingNote,
) -> Result<(), RegistrationError> {
    c.execute(
        "INSERT INTO finding_activities (finding_id, action, message, author, created_at_millis) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![finding.cast_signed(), action.as_str(), note.message, note.author, now_millis()?],
    )
    .map_err(storage_error)?;
    Ok(())
}

impl SqliteProjectRepository {
    fn notes_reader<T>(
        &self,
        record: u64,
        read: impl FnOnce(&Connection) -> Result<T, RegistrationError>,
    ) -> Result<T, RegistrationError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| RegistrationError::new("storage", "Project storage lock is poisoned"))?;
        self.ensure_record_workspace(&connection, record)?;
        load_record(&connection, record)?;
        read(&connection)
    }

    pub(super) fn add_check(
        &self,
        record: u64,
        input: &NewCheck,
    ) -> Result<Check, RegistrationError> {
        input.validate()?;
        self.immediate_writer(|c| {
            self.ensure_record_workspace(c, record)?;
            load_record(c, record)?;
            c.execute(
                "INSERT INTO checks (record_id, name, verdict, message, author, created_at_millis) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    record.cast_signed(),
                    input.name,
                    input.verdict.as_str(),
                    input.message,
                    input.author,
                    now_millis()?
                ],
            )
            .map_err(storage_error)?;
            let id = c.last_insert_rowid().cast_unsigned();
            insert_update(c, record, RecordUpdateKind::CheckAdded { check_id: id })?;
            c.query_row(
                &format!("SELECT {CHECK_COLUMNS} FROM checks WHERE id = ?1"),
                [id.cast_signed()],
                check,
            )
            .map_err(storage_error)
        })
    }

    pub(super) fn delete_check(&self, id: u64) -> Result<Check, RegistrationError> {
        self.immediate_writer(|c| {
            let found = c
                .query_row(
                    &format!("SELECT {CHECK_COLUMNS} FROM checks WHERE id = ?1"),
                    [id.cast_signed()],
                    check,
                )
                .optional()
                .map_err(storage_error)?
                .ok_or_else(|| RegistrationError::new("check-not-found", "Check does not exist"))?;
            self.ensure_record_workspace(c, found.record_id)?;
            if found.migrated {
                return Err(RegistrationError::new(
                    "migrated-note",
                    "a Check carried over by the upgrade cannot be deleted",
                ));
            }
            c.execute("DELETE FROM checks WHERE id = ?1", [id.cast_signed()])
                .map_err(storage_error)?;
            insert_update(
                c,
                found.record_id,
                RecordUpdateKind::CheckDeleted { check_id: id },
            )?;
            Ok(found)
        })
    }

    pub(super) fn list_checks(&self, record: u64) -> Result<Vec<Check>, RegistrationError> {
        self.notes_reader(record, |c| record_checks(c, record))
    }

    pub(super) fn raise_finding(
        &self,
        record: u64,
        input: &FindingNote,
    ) -> Result<Finding, RegistrationError> {
        input.validate()?;
        self.immediate_writer(|c| {
            self.ensure_record_workspace(c, record)?;
            load_record(c, record)?;
            c.execute(
                "INSERT INTO findings (record_id, state) VALUES (?1, 'open')",
                [record.cast_signed()],
            )
            .map_err(storage_error)?;
            let id = c.last_insert_rowid().cast_unsigned();
            activity_insert(c, id, FindingAction::Raise, input)?;
            insert_update(
                c,
                record,
                RecordUpdateKind::FindingRaised { finding_id: id },
            )?;
            load_finding(c, id)
        })
    }

    pub(super) fn change_finding(
        &self,
        id: u64,
        to: FindingState,
        input: &FindingNote,
    ) -> Result<Finding, RegistrationError> {
        input.validate()?;
        self.immediate_writer(|c| {
            let finding = load_finding(c, id)?;
            self.ensure_record_workspace(c, finding.record_id)?;
            if finding.state == to {
                return Err(match to {
                    FindingState::Resolved => RegistrationError::new(
                        "finding-resolved",
                        "the Finding is already Resolved",
                    ),
                    FindingState::Open => {
                        RegistrationError::new("finding-open", "the Finding is already Open")
                    }
                });
            }
            if to == FindingState::Open && finding.migrated {
                return Err(RegistrationError::new(
                    "migrated-note",
                    "a Resolved Finding carried over by the upgrade cannot be reopened; raise a new one",
                ));
            }
            c.execute(
                "UPDATE findings SET state = ?2 WHERE id = ?1",
                params![id.cast_signed(), to.as_str()],
            )
            .map_err(storage_error)?;
            activity_insert(c, id, to.entering_action(), input)?;
            let kind = match to {
                FindingState::Resolved => RecordUpdateKind::FindingResolved { finding_id: id },
                FindingState::Open => RecordUpdateKind::FindingReopened { finding_id: id },
            };
            insert_update(c, finding.record_id, kind)?;
            load_finding(c, id)
        })
    }

    pub(super) fn list_findings(&self, record: u64) -> Result<Vec<Finding>, RegistrationError> {
        self.notes_reader(record, |c| record_findings(c, record))
    }
}
