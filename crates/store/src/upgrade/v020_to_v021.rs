//! The 20 to 21 step: the only schema step this version runs.
//!
//! Every schema 20 table falls in one of three groups. `DROPPED` tables are gone
//! after the step. `REWRITTEN` tables change rows and each has its own check in
//! `verify`. Every other table is kept and must come through row for row,
//! unchanged, which `kept_tables_are_unchanged` proves.
use forge_app::{RegistrationError, storage_upgrade::TableInventory};
use rusqlite::Connection;

use super::{error, storage_error};

/// DDL and data changes of the step, applied in the migration transaction.
pub(super) const SQL: &str = include_str!("v020_to_v021.sql");

/// Tables the step drops. Keep in step with `v020_to_v021.sql`.
pub(super) const DROPPED: [&str; 11] = [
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
    "workspace_profile_preflight_blockers",
];

/// Kept tables whose rows the step rewrites. Each needs its own check in `verify`.
const REWRITTEN: [&str; 0] = [];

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

/// Run the step. The caller holds the migration transaction.
pub(super) fn apply(c: &Connection) -> Result<(), RegistrationError> {
    c.execute_batch(SQL).map_err(storage_error)?;
    c.pragma_update(None, "user_version", 21)
        .map_err(storage_error)
}

/// In-transaction checks after `apply`, in order. Any error rolls back the step.
/// The caller then inspects the result as schema 21, which proves the schema matches
/// and every Record decodes.
pub(super) fn verify(c: &Connection, before: &[TableInventory]) -> Result<(), RegistrationError> {
    super::check_integrity(c)?;
    super::check_foreign_keys(c)?;
    let after = super::inventory(c)?;
    kept_tables_are_unchanged(before, &after)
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
