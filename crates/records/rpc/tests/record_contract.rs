use forge_records_rpc::{
    ListRecordsRequest, OpenTaskRequest, OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest,
    SelectedRecordRequest,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

#[test]
fn check_and_finding_payloads_use_record_ownership_without_aliases() {
    fn owner_contract<T: DeserializeOwned + Serialize>(valid: Value) {
        let response: T = serde_json::from_value(valid.clone()).unwrap();
        let serialized = serde_json::to_value(response).unwrap();
        assert_eq!(serialized["record_id"], 7);
        assert!(serialized.get("task_id").is_none());
        let mut invalid = valid;
        invalid["task_id"] = 7.into();
        assert!(serde_json::from_value::<T>(invalid.clone()).is_err());
        invalid.as_object_mut().unwrap().remove("record_id");
        assert!(serde_json::from_value::<T>(invalid).is_err());
    }
    owner_contract::<forge_records_rpc::Check>(json!({"id":1,"record_id":7,"name":"Review",
        "verdict":"pass","message":"Read it","author":null,"created_at_millis":123,
        "labels":[],"invalidated":false,"migrated":false}));
    let activity = json!({"id":1,"finding_id":1,"action":"raise","author":"reviewer",
        "message":"Review issue","created_at_millis":123,"labels":[]});
    owner_contract::<forge_records_rpc::Finding>(json!({"id":1,"record_id":7,"state":"open",
        "message":"Review issue","author":"reviewer","created_at_millis":123,"labels":[],
        "migrated":false,"activities":[activity]}));
}

#[test]
fn selected_requests_need_one_workspace_and_carry_no_cwd() {
    for input in [
        r#"{"workspace":"one","workspace":"two","record":7}"#,
        r#"{"workspace":"one","record":7,"record":8}"#,
        r#"{"record":7}"#,
        r#"{"workspace":null,"record":7}"#,
        r#"{"workspace":"one","cwd":"/one","record":7}"#,
        r#"{"cwd":"/one","record":7}"#,
    ] {
        assert!(
            serde_json::from_str::<SelectedRecordRequest<forge_records_rpc::CheckListRequest>>(
                input
            )
            .is_err()
        );
    }
}

fn rejects_obsolete_classification<T: DeserializeOwned + Serialize>(valid: &Value) {
    // The supported envelope must still round-trip with explicit Workspace routing.
    let request: SelectedRecordRequest<T> = serde_json::from_value(valid.clone()).unwrap();
    assert!(
        serde_json::to_value(request)
            .unwrap()
            .get("task_kind")
            .is_none()
    );
    for obsolete in ["task_kind", "kind"] {
        for value in [json!("research"), Value::Null] {
            let mut invalid = valid.clone();
            invalid[obsolete] = value;
            assert!(
                serde_json::from_value::<SelectedRecordRequest<T>>(invalid).is_err(),
                "obsolete {obsolete} must be rejected, not ignored"
            );
        }
    }
}

fn rejects_obsolete_owner_selector<T: DeserializeOwned + Serialize>(mut valid: Value) {
    valid["workspace"] = "test".into();
    valid["record"] = 7.into();
    let request: SelectedRecordRequest<T> = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(serde_json::to_value(request).unwrap()["record"], 7);
    for obsolete in ["task", "task_id"] {
        let mut with_alias = valid.clone();
        with_alias[obsolete] = 7.into();
        assert!(serde_json::from_value::<SelectedRecordRequest<T>>(with_alias.clone()).is_err());
        with_alias.as_object_mut().unwrap().remove("record");
        assert!(serde_json::from_value::<SelectedRecordRequest<T>>(with_alias).is_err());
    }
}

#[test]
fn record_check_and_finding_selectors_have_no_task_aliases() {
    rejects_obsolete_owner_selector::<forge_records_rpc::CheckListRequest>(json!({}));
    rejects_obsolete_owner_selector::<forge_records_rpc::CheckAddRequest>(json!({"check":{
        "name":"Review","verdict":"pass","message":"Read it"}}));
    rejects_obsolete_owner_selector::<forge_records_rpc::FindingListRequest>(json!({"open":true}));
    rejects_obsolete_owner_selector::<forge_records_rpc::FindingRaiseRequest>(
        json!({"note":{"message":"Missing validation"}}),
    );
}

#[test]
fn record_creation_and_discovery_reject_removed_classification_inputs() {
    rejects_obsolete_classification::<OpenTaskRequest>(&json!({
        "workspace":"test", "body":"Describe any deliverable", "generated_by_ids":[]
    }));
    rejects_obsolete_classification::<OpenTaskUnderSpecRequest>(&json!({
        "workspace":"test", "body":"Describe any deliverable", "spec_id":1, "generated_by_ids":[]
    }));
    rejects_obsolete_classification::<OpenTaskUnderWayfinderRequest>(&json!({
        "workspace":"test", "body":"Describe any deliverable", "wayfinder_id":1, "generated_by_ids":[]
    }));
    rejects_obsolete_classification::<ListRecordsRequest>(&json!({"workspace":"test"}));
}
