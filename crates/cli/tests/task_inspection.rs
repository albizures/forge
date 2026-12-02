use forge_cli::{render_record, render_record_list};
use forge_rpc::{ListRecordsResponse, RecordResponse};

fn record() -> RecordResponse {
    serde_json::from_value(serde_json::json!({
        "workspace_id": "test", "id": 7, "record_type": "task", "body": "Inspect",
        "execution_mode": "manual", "project_scope": {"project_slugs": ["api"]},
        "status": "in_progress", "completion_resolution": null, "relationships": [],
        "checks": [{"id": 1, "record_id": 7, "name": "Review", "description": "Review output",
            "position": 0, "profile_revision": 1, "version": 1, "latest_assessment": null,
            "current_verdict": null, "project": "api"}],
        "activity": {"stack": null}
    }))
    .unwrap()
}

#[test]
fn task_record_renders_pending_checks_without_assignment_activity() {
    let record = record();
    let text = render_record(&record);
    for expected in ["in_progress", "Checks remaining: 1/1", "Review [pending]"] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    for removed in [
        "Assignment",
        "assignment",
        "Retained resources",
        "Dispatch Hold",
    ] {
        assert!(!text.contains(removed), "stale {removed}: {text}");
    }
    let json = serde_json::to_value(&record).unwrap();
    for removed in [
        "state",
        "assignment_id",
        "historical_assignment_state",
        "acknowledged_at_millis",
        "retained_resources",
    ] {
        assert!(json["activity"].get(removed).is_none(), "stale {removed}");
    }
    assert_eq!(
        serde_json::from_value::<RecordResponse>(json).unwrap(),
        record
    );
    assert_eq!(
        render_record_list(&ListRecordsResponse {
            records: vec![record]
        }),
        text
    );
}

#[test]
fn records_without_activity_still_decode() {
    let mut json = serde_json::to_value(record()).unwrap();
    json.as_object_mut().unwrap().remove("activity");
    assert!(
        serde_json::from_value::<RecordResponse>(json)
            .unwrap()
            .activity
            .is_none()
    );
}
