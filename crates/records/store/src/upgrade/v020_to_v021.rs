//! The 20 to 21 step: the only schema step this version runs.
//!
//! Every schema 20 table falls in one of four groups. `DROPPED` tables are gone
//! after the step. `REWRITTEN` tables change shape or rows and each has its own
//! check in `verify`. `CONVERTED` tables become the Check and Finding notes, checked
//! by exact counts and IDs. Every other table is kept and must come through row for
//! row, unchanged, which `kept_tables_are_unchanged` proves.
use forge_records_app::{RegistrationError, storage_upgrade::TableInventory};
use rusqlite::Connection;

use super::{error, storage_error};

/// DDL and data changes of the step, applied in the migration transaction.
/// The notes part creates its tables from the same DDL as a fresh store.
pub(super) const SQL: &str = concat!(
    include_str!("v020_to_v021.sql"),
    include_str!("../schema/notes.sql"),
    include_str!("v020_to_v021_notes.sql"),
);

/// Tables the step drops. Keep in step with `v020_to_v021.sql`.
pub(super) const DROPPED: [&str; 32] = [
    "agent_assignment_resources",
    "agent_assignments",
    "agent_dispatch_configuration",
    "agent_profiles",
    "assignment_authorization_audits",
    "assignment_check_attempts",
    "assignment_context_bootstrap",
    "assignment_execution_bindings",
    "assignment_nudges",
    "assignment_prompt_intents",
    "assignment_sessions",
    "assignment_unknown_resource_resolutions",
    "builds_on_dependencies",
    "check_activities",
    "dispatch_holds",
    "dispatch_provider_generation",
    "ordering_only_dependencies",
    "project_agent_dispatch_configuration",
    "project_check_template_changes",
    "project_check_templates",
    "record_attempts",
    "record_work",
    "record_work_invalidations",
    "retained_work_recoveries",
    "task_base_commits",
    "task_progress",
    "task_progress_resets",
    "task_retry_counts",
    "task_stacks",
    "task_unchanged_results",
    "workspace_dispatch_configuration",
    "workspace_profile_preflight_blockers",
];

/// Kept tables whose rows the step rewrites. Each needs its own check in `verify`.
const REWRITTEN: [&str; 3] = ["record_relationships", "record_updates", "records"];

/// Schema 20 tables that become `checks`, `findings` and the new `finding_activities`.
pub(super) const CONVERTED: [&str; 5] = [
    "check_assessments",
    "check_invalidations",
    "finding_activities",
    "record_checks",
    "record_findings",
];

/// Converted notes keep exactly the IDs of their sources: every Assessment is a Check,
/// every Finding and every Finding activity is kept. Never-assessed Checks are dropped.
const CHECK_IDS_BEFORE: &str =
    "SELECT a.id, c.record_id FROM check_assessments a JOIN record_checks c ON c.id = a.check_id";
const CHECK_IDS_AFTER: &str = "SELECT id, record_id FROM checks";
const INVALIDATED_BEFORE: &str = "SELECT assessment_id FROM check_invalidations";
const INVALIDATED_AFTER: &str = "SELECT id FROM checks WHERE invalidated = 1";
const FINDING_IDS_BEFORE: &str = "SELECT id, record_id FROM record_findings";
const FINDING_IDS_AFTER: &str = "SELECT id, record_id FROM findings";
const ACTIVITY_IDS_BEFORE: &str = "SELECT id, finding_id FROM finding_activities";
const ACTIVITY_IDS_AFTER: &str = "SELECT id, finding_id FROM finding_activities";

/// What `records` keeps: every field but `execution_mode`.
const RECORD_FIELDS: &str =
    "SELECT id, record_type, workspace_id, body, status, completion_resolution FROM records";

/// What `record_updates` keeps: every schema 20 field. The reopen and note fields are new.
const UPDATE_FIELDS: &str = "SELECT id, record_id, created_at_millis, kind, from_mode, to_mode, mode_actor, mode_message, assessment_id, finding_activity_id, from_status, to_status, related_record_id, comment_id, relationship_kind FROM record_updates";

/// What `record_relationships` keeps: every row, with each prerequisite link of any
/// schema 20 form (Builds-On, legacy, ordering-only), stored as `depends-on`, as `waits-for`.
const RELATIONSHIPS_BEFORE: &str = "SELECT from_id, to_id, parent_id, child_id, CASE kind WHEN 'depends-on' THEN 'waits-for' ELSE kind END FROM record_relationships";
const RELATIONSHIPS_AFTER: &str =
    "SELECT from_id, to_id, parent_id, child_id, kind FROM record_relationships";

/// Digests of what the reshaped tables keep, taken before the step.
pub(super) struct Kept {
    records: (u64, String),
    updates: (u64, String),
    relationships: (u64, String),
    checks: (u64, String),
    invalidated: (u64, String),
    findings: (u64, String),
    activities: (u64, String),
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

/// A Finding converts only with an activity that gives its state; one without is
/// refused by name rather than guessed.
fn findings_have_a_state(c: &Connection) -> Result<(), RegistrationError> {
    let stateless = strings(
        c,
        "SELECT 'Record ' || record_id || ' Finding ' || id || ' cannot be read by this version: it has no raise, resolve, dismiss, reopen or respond activity' FROM record_findings f WHERE NOT EXISTS (SELECT 1 FROM finding_activities a WHERE a.finding_id = f.id AND a.action NOT IN ('note', 'amend', 'assign-verification')) ORDER BY id",
        [],
    )?;
    match stateless.into_iter().next() {
        Some(row) => Err(error(row)),
        None => Ok(()),
    }
}

/// Run the step. The caller holds the migration transaction. Returns what the
/// reshaped tables must still hold afterwards.
pub(super) fn apply(c: &Connection) -> Result<Kept, RegistrationError> {
    findings_have_a_state(c)?;
    let kept = Kept {
        records: super::rows_digest(c, RECORD_FIELDS)?,
        updates: super::rows_digest(c, UPDATE_FIELDS)?,
        relationships: super::rows_digest(c, RELATIONSHIPS_BEFORE)?,
        checks: super::rows_digest(c, CHECK_IDS_BEFORE)?,
        invalidated: super::rows_digest(c, INVALIDATED_BEFORE)?,
        findings: super::rows_digest(c, FINDING_IDS_BEFORE)?,
        activities: super::rows_digest(c, ACTIVITY_IDS_BEFORE)?,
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
    reshaped_tables_keep_their_fields(c, kept)?;
    notes_keep_their_ids(c, kept)
}

/// Exact counts and IDs: one Check per Assessment under its ID and owner, invalidated
/// exactly where an invalidation was, and every Finding and Finding activity under its
/// own ID and owner.
fn notes_keep_their_ids(c: &Connection, kept: &Kept) -> Result<(), RegistrationError> {
    for (after, before, what) in [
        (CHECK_IDS_AFTER, &kept.checks, "one Check per Assessment"),
        (
            INVALIDATED_AFTER,
            &kept.invalidated,
            "an invalidated Check per invalidation",
        ),
        (FINDING_IDS_AFTER, &kept.findings, "every Finding"),
        (
            ACTIVITY_IDS_AFTER,
            &kept.activities,
            "every Finding activity",
        ),
    ] {
        let found = super::rows_digest(c, after)?;
        if &found != before {
            return Err(error(format!(
                "the step did not keep {what} under its ID: expected {} rows, found {}",
                before.0, found.0
            )));
        }
    }
    Ok(())
}

/// Field-by-field: every row of `records` and `record_updates` keeps its ID and every
/// field it had, and no old Update gains reopen or note fields. Every `record_relationships` row
/// is kept, and only a prerequisite link's kind changes, to `waits-for`.
fn reshaped_tables_keep_their_fields(c: &Connection, kept: &Kept) -> Result<(), RegistrationError> {
    if super::rows_digest(c, RECORD_FIELDS)? != kept.records {
        return Err(error("the step changed the kept fields of records"));
    }
    if super::rows_digest(c, UPDATE_FIELDS)? != kept.updates {
        return Err(error("the step changed the kept fields of record_updates"));
    }
    if super::rows_digest(c, RELATIONSHIPS_AFTER)? != kept.relationships {
        return Err(error(
            "the step did not carry every record_relationships row, with prerequisite links as waits-for",
        ));
    }
    let filled: i64 = c
        .query_row(
            "SELECT count(*) FROM record_updates WHERE message IS NOT NULL OR previous_resolution IS NOT NULL OR check_id IS NOT NULL OR finding_id IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(storage_error)?;
    if filled != 0 {
        return Err(error(format!(
            "the step wrote new fields into {filled} old record_updates rows"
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
        } else if REWRITTEN.contains(&name) || CONVERTED.contains(&name) {
            // Checked on its own in `verify`.
        } else if kept != Some(table) {
            return Err(error(format!("the step changed kept table {name}")));
        }
    }
    Ok(())
}
