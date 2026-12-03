//! Forced failures of each in-transaction check of the 20 to 21 step. A source
//! Record this version cannot decode is covered through the public entry point in
//! `tests/storage_upgrades.rs`.
use super::*;
use crate::SqliteProjectRepository;

#[test]
fn a_fresh_store_is_the_pristine_target_schema() {
    let repo = SqliteProjectRepository::in_memory().unwrap();
    let c = repo.connection.lock().unwrap();
    let actual = inspection(&c).unwrap();
    assert_eq!(actual.schema, Some(capabilities().target_schema));
    assert!(actual.pristine);
}

fn synthetic_twenty() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(include_str!("upgrade/schema20.sql"))
        .unwrap();
    c.execute_batch(include_str!("../tests/fixtures/schema20_synthetic.sql"))
        .unwrap();
    c
}

/// Forces one in-transaction check to fail and proves the whole step rolled back.
fn assert_rolled_back(fault: &str, expected: &str) {
    let mut c = synthetic_twenty();
    let before = inspection(&c).unwrap();

    let refused = migrate_connection(&mut c, |tx| tx.execute_batch(fault).map_err(storage_error))
        .unwrap_err();

    assert!(refused.message.contains(expected), "{}", refused.message);
    assert_eq!(inspection(&c).unwrap(), before);
}

#[test]
fn a_failed_integrity_check_rolls_back_the_step() {
    assert_rolled_back(
        "PRAGMA ignore_check_constraints = ON;
         UPDATE records SET status = 'lost' WHERE id = 4;
         PRAGMA ignore_check_constraints = OFF;",
        "SQLite integrity check failed",
    );
}

#[test]
fn a_failed_foreign_key_check_rolls_back_the_step() {
    assert_rolled_back(
        "PRAGMA defer_foreign_keys = ON;
         INSERT INTO record_comments VALUES (99, 999, 1, NULL, 'Orphan');",
        "foreign key validation failed: record_comments row 99 has no records",
    );
}

#[test]
fn a_changed_kept_row_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE worktree_claims SET state = 'active' WHERE record_id = 10",
        "the step changed kept table worktree_claims",
    );
}

#[test]
fn a_dropped_table_left_behind_rolls_back_the_step() {
    assert_rolled_back(
        "CREATE TABLE assignment_nudges (assignment_id TEXT)",
        "the step kept dropped table assignment_nudges",
    );
}

#[test]
fn a_changed_kept_record_field_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE records SET body = 'Rewritten' WHERE id = 4",
        "the step changed the kept fields of records",
    );
}

#[test]
fn a_changed_kept_update_field_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE record_updates SET created_at_millis = 1 WHERE id = 12",
        "the step changed the kept fields of record_updates",
    );
}

#[test]
fn reopen_fields_on_an_old_update_roll_back_the_step() {
    assert_rolled_back(
        "UPDATE record_updates SET message = 'Invented' WHERE id = 5",
        "the step wrote new fields into 1 old record_updates rows",
    );
}

#[test]
fn a_note_reference_on_an_old_update_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE record_updates SET check_id = 1 WHERE id = 6",
        "the step wrote new fields into 1 old record_updates rows",
    );
}

#[test]
fn a_lost_assessment_rolls_back_the_step() {
    assert_rolled_back(
        "DELETE FROM checks WHERE id = 1",
        "the step did not keep one Check per Assessment under its ID",
    );
}

#[test]
fn a_moved_check_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE checks SET record_id = 10 WHERE id = 1",
        "the step did not keep one Check per Assessment under its ID",
    );
}

#[test]
fn a_dropped_invalidation_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE checks SET invalidated = 0 WHERE id = 2",
        "the step did not keep an invalidated Check per invalidation under its ID",
    );
}

#[test]
fn a_moved_finding_rolls_back_the_step() {
    assert_rolled_back(
        "UPDATE findings SET record_id = 10 WHERE id = 2",
        "the step did not keep every Finding under its ID",
    );
}

#[test]
fn a_lost_finding_activity_rolls_back_the_step() {
    assert_rolled_back(
        "DELETE FROM finding_activities WHERE id = 12",
        "the step did not keep every Finding activity under its ID",
    );
}

#[test]
fn a_lost_prerequisite_link_rolls_back_the_step() {
    assert_rolled_back(
        "DELETE FROM record_relationships WHERE from_id = 6 AND to_id = 2",
        "the step did not carry every record_relationships row, with prerequisite links as waits-for",
    );
}
