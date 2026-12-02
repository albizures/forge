//! The 20 to 21 step: the only schema step this version runs.
//!
//! Every schema 20 table falls in one of three groups. `DROPPED` tables are gone
//! after the step. `REWRITTEN` tables change shape or rows and each has its own
//! check in `verify`. Every other table is kept and must come through row for row,
//! unchanged, which `kept_tables_are_unchanged` proves.
use forge_app::{RegistrationError, storage_upgrade::TableInventory};
use rusqlite::Connection;

use super::{error, storage_error};

/// DDL and data changes of the step, applied in the migration transaction.
pub(super) const SQL: &str = include_str!("v020_to_v021.sql");

/// Tables the step drops. Keep in step with `v020_to_v021.sql`.
pub(super) const DROPPED: [&str; 14] = [
    "agent_dispatch_configuration",
    "assignment_authorization_audits",
    "assignment_context_bootstrap",
    "assignment_execution_bindings",
    "assignment_nudges",
    "assignment_prompt_intents",
    "assignment_sessions",
    "dispatch_provider_generation",
    "project_agent_dispatch_configuration",
    "retained_work_recoveries",
    "task_progress",
    "task_progress_resets",
    "task_retry_counts",
    "workspace_profile_preflight_blockers",
];

/// Kept tables whose rows the step rewrites. Each needs its own check in `verify`.
const REWRITTEN: [&str; 2] = ["record_updates", "records"];

/// What `records` keeps: every field but `execution_mode`.
const RECORD_FIELDS: &str =
    "SELECT id, record_type, workspace_id, body, status, completion_resolution FROM records";

/// What `record_updates` keeps: every schema 20 field. The reopen fields are new.
const UPDATE_FIELDS: &str = "SELECT id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message, assessment_id, finding_activity_id, from_status, to_status, related_record_id, comment_id, relationship_kind FROM record_updates";

/// Digests of what the reshaped tables keep, taken before the step.
pub(super) struct Kept {
    records: (u64, String),
    updates: (u64, String),
}

/// What refuses the step at a schema 20 source: open Assignments, unretired
/// Assignment resources and a live dispatch scan lease. Each names its rows.
pub(super) fn blockers(c: &Connection, now: i64) -> Result<Vec<String>, RegistrationError> {
    let mut blockers = strings(
        c,
        "SELECT 'open Assignment ' || id || ' on Record ' || record_id FROM agent_assignments WHERE closed_at_millis IS NULL ORDER BY id",
        [],
    )?;
    blockers.extend(strings(
        c,
        "SELECT 'unretired Assignment resource ' || resource_kind || ' ' || resource_id || ' of Assignment ' || assignment_id FROM agent_assignment_resources WHERE retired_at_millis IS NULL ORDER BY assignment_id, resource_kind, resource_id",
        [],
    )?);
    blockers.extend(strings(
        c,
        "SELECT 'live dispatch scan lease held by ' || coalesce(scan_lease_owner, 'an unknown owner') || ' until ' || scan_lease_until_millis FROM agent_dispatch_configuration WHERE scan_lease_until_millis > ?1",
        [now],
    )?);
    Ok(blockers)
}

fn strings(
    c: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<String>, RegistrationError> {
    c.prepare(sql)
        .map_err(storage_error)?
        .query_map(params, |r| r.get(0))
        .map_err(storage_error)?
        .collect::<Result<_, _>>()
        .map_err(storage_error)
}

/// Run the step. The caller holds the migration transaction. Returns what the
/// reshaped tables must still hold afterwards.
pub(super) fn apply(c: &Connection) -> Result<Kept, RegistrationError> {
    let kept = Kept {
        records: super::rows_digest(c, RECORD_FIELDS)?,
        updates: super::rows_digest(c, UPDATE_FIELDS)?,
    };
    c.execute_batch(SQL).map_err(storage_error)?;
    c.pragma_update(None, "user_version", 21)
        .map_err(storage_error)?;
    Ok(kept)
}

/// In-transaction checks after `apply`, in order. Any error rolls back the step.
/// The caller then inspects the result as schema 21, which proves the schema matches
/// and every Record decodes.
pub(super) fn verify(
    c: &Connection,
    before: &[TableInventory],
    kept: &Kept,
) -> Result<(), RegistrationError> {
    super::check_integrity(c)?;
    super::check_foreign_keys(c)?;
    let after = super::inventory(c)?;
    kept_tables_are_unchanged(before, &after)?;
    reshaped_tables_keep_their_fields(c, kept)
}

/// Field-by-field: every row of `records` and `record_updates` keeps its ID and every
/// field it had, and no old Update gains reopen fields.
fn reshaped_tables_keep_their_fields(c: &Connection, kept: &Kept) -> Result<(), RegistrationError> {
    if super::rows_digest(c, RECORD_FIELDS)? != kept.records {
        return Err(error("the step changed the kept fields of records"));
    }
    if super::rows_digest(c, UPDATE_FIELDS)? != kept.updates {
        return Err(error("the step changed the kept fields of record_updates"));
    }
    let filled: i64 = c
        .query_row(
            "SELECT count(*) FROM record_updates WHERE message IS NOT NULL OR previous_resolution IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(storage_error)?;
    if filled != 0 {
        return Err(error(format!(
            "the step wrote reopen fields into {filled} old record_updates rows"
        )));
    }
    Ok(())
}

fn kept_tables_are_unchanged(
    before: &[TableInventory],
    after: &[TableInventory],
) -> Result<(), RegistrationError> {
    for table in before {
        let name = table.name.as_str();
        let kept = after.iter().find(|t| t.name == name);
        if DROPPED.contains(&name) {
            if kept.is_some() {
                return Err(error(format!("the step kept dropped table {name}")));
            }
        } else if REWRITTEN.contains(&name) {
            // Checked on its own in `verify`.
        } else if kept != Some(table) {
            return Err(error(format!("the step changed kept table {name}")));
        }
    }
    Ok(())
}
