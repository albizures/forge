use forge_cli::{render_record, render_record_list};
use forge_rpc::{ListRecordsResponse, RecordResponse};

fn record() -> RecordResponse {
    serde_json::from_value(serde_json::json!({
        "workspace_id": "test", "id": 7, "record_type": "task", "body": "Inspect",
        "project_scope": {"project_slugs": ["api"]},
        "status": "in_progress", "completion_resolution": null, "relationships": [],
        "checks": [{"id": 1, "record_id": 7, "name": "Review", "description": "Review output",
            "position": 0, "profile_revision": 1, "version": 1, "latest_assessment": null,
            "current_verdict": null, "project": "api"}]
    }))
    .unwrap()
}

#[test]
fn task_record_renders_pending_checks_without_activity() {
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
    assert!(json.get("activity").is_none(), "{json}");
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
