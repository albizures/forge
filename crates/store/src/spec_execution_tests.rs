//! Entry-point matrix for Spec execution, including legacy state and retained recovery facts.
use super::*;
use forge_app::outcomes::{AttemptInput, Evidence, WorkInvalidationInput};

fn evidence(commit: &str) -> Evidence {
    Evidence::Repository { repository: "/stack-project".into(), commit: commit.into() }
}
fn attempt(store: &SqliteProjectRepository, task: u64, id: &str, commit: &str) -> AttemptInput {
    AttemptInput { id: id.into(), check_id: store.list_record_checks(task).unwrap()[0].id,
        generation: store.record_work_state(task).unwrap().generation,
        evidence: evidence(commit), actor: "operator".into() }
}
fn status(store: &SqliteProjectRepository, id: u64, value: &str) {
    // Historical snapshots deliberately bypass today's public lifecycle gates.
    store.connection.lock().unwrap().execute("UPDATE records SET status = ?2 WHERE id = ?1",
        params![id.cast_signed(), value]).unwrap();
}

#[test]
fn legacy_started_partial_plan_rejects_root_and_successor_without_rewriting_pins() {
    let store = fixture();
    let parent = spec(&store);
    let first = child(&store, parent);
    let second = child(&store, parent);
    store.relate_records(second, first, RecordRelationshipKind::DependsOn).unwrap();
    status(&store, parent, "in_progress");
    status(&store, first, "done");
    let before = store.list_record_checks(second).unwrap();
    let error = store.start_record(second).unwrap_err();
    assert_eq!(error.code, "invalid-spec-plan");
    assert!(error.message.contains(&format!("Task {second}, prerequisite {first}")));
    status(&store, first, "open");
    assert_eq!(store.start_record(first).unwrap_err().code, "invalid-spec-plan");
    assert_eq!(store.list_record_checks(second).unwrap(), before);
    assert!(store.task_stack(second).unwrap().is_none());
    assert_eq!(store.configure_task_stack(first, &root()).unwrap_err().code, "spec-plan-started");
}

#[test]
fn legacy_wrong_predecessor_commit_blocks_without_repinning_or_rewriting_done_evidence() {
    let store = fixture();
    let parent = spec(&store);
    let first = child(&store, parent);
    let second = child(&store, parent);
    store.configure_task_stack(first, &root()).unwrap();
    link(&store, second, first);
    pin(&store, first, &"a".repeat(40));
    store.start_record(parent).unwrap();
    complete(&store, first, &"b".repeat(40));
    pin(&store, second, &"b".repeat(40));
    let history = store.record_work_state(first).unwrap();
    let checks = store.list_record_checks(first).unwrap();
    let c = store.connection.lock().unwrap();
    for table in ["task_stacks", "task_base_commits"] {
        c.execute(&format!("UPDATE {table} SET base_commit = ?2 WHERE record_id = ?1"),
            params![second.cast_signed(), "c".repeat(40)]).unwrap();
    }
    drop(c);
    let error = store.start_record(second).unwrap_err();
    assert_eq!(error.code, "stack-blocked");
    assert!(error.message.contains(&format!("Stack Predecessor {first}")));
    assert_eq!(store.task_base_commit(second).unwrap(), Some("c".repeat(40)));
    assert_eq!(store.record_work_state(first).unwrap(), history);
    assert_eq!(store.list_record_checks(first).unwrap(), checks);
    assert_eq!(store.show_record(second).unwrap().status, RecordStatus::Open);
}

#[test]
fn wrong_initial_checkout_and_retained_base_block_but_explicit_safe_evidence_refresh_works() {
    let store = fixture();
    let parent = spec(&store);
    let first = child(&store, parent);
    let second = child(&store, parent);
    store.configure_task_stack(first, &root()).unwrap();
    link(&store, second, first);
    pin(&store, first, &"a".repeat(40));
    store.start_record(parent).unwrap();
    complete(&store, first, &"b".repeat(40));
    pin(&store, second, &"b".repeat(40));
    let checks = store.list_record_checks(second).unwrap();
    store.start_record(second).unwrap();
    let wrong = attempt(&store, second, "wrong", &"a".repeat(40));
    assert_eq!(store.begin_record_attempt(second, &wrong).unwrap_err().code, "stack-blocked");
    assert!(store.record_work_state(second).unwrap().input.is_none());
    // Historical bad pins are diagnosed, not changed to fit the latest observation.
    store.connection.lock().unwrap().execute("UPDATE task_base_commits SET base_commit = ?2 WHERE record_id = ?1",
        params![second.cast_signed(), "a".repeat(40)]).unwrap();
    assert_eq!(store.begin_record_attempt(second, &attempt(&store, second, "bad-pin", &"b".repeat(40))).unwrap_err().code, "stack-blocked");
    store.connection.lock().unwrap().execute("UPDATE task_base_commits SET base_commit = ?2 WHERE record_id = ?1",
        params![second.cast_signed(), "b".repeat(40)]).unwrap();
    // Only fixture restoration above edits pins; recovery below uses supported APIs.
    store.invalidate_record_work(second, &WorkInvalidationInput { generation: 1, evidence: evidence(&"b".repeat(40)), actor: "operator".into(), message: "Verified correct retained checkout; refresh work".into() }).unwrap();
    let fresh = attempt(&store, second, "fresh", &"b".repeat(40));
    store.begin_record_attempt(second, &fresh).unwrap();
    assert_eq!(fresh.generation, 2);
    assert_eq!(store.task_base_commit(second).unwrap(), Some("b".repeat(40)));
    for (after, before) in store.list_record_checks(second).unwrap().iter().zip(checks) {
        assert_eq!(after.id, before.id);
        assert_eq!(after.profile_revision, before.profile_revision);
        assert_eq!(after.description, before.description);
        assert_eq!(after.version, before.version + 1);
    }
    assert_eq!(store.show_record(first).unwrap().status, RecordStatus::Done);
}
