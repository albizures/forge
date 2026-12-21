use forge_records_rpc::{
    ListRecordsRequest, OpenTaskRequest, OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest,
};
use forge_records_rpc::{ProjectAddRequest, ReadyRecordsRequest};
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
        "verdict":"pass","message":"Read it","author":null,"created_at_millis":123}));
    let activity = json!({"id":1,"finding_id":1,"action":"raise","author":"reviewer",
        "message":"Review issue","created_at_millis":123});
    owner_contract::<forge_records_rpc::Finding>(json!({"id":1,"record_id":7,"state":"open",
        "message":"Review issue","author":"reviewer","created_at_millis":123,
        "activities":[activity]}));
}

/// Requests of protocol 1 named a Workspace or a working directory.
#[test]
fn requests_name_no_workspace_and_no_cwd() {
    fn refuses_old_selectors<T: DeserializeOwned>(valid: &Value) {
        assert!(
            serde_json::from_value::<T>(valid.clone()).is_ok(),
            "{valid}"
        );
        for old in ["workspace", "cwd"] {
            let mut invalid = valid.clone();
            invalid[old] = "/one".into();
            assert!(serde_json::from_value::<T>(invalid).is_err(), "{old}");
        }
    }
    refuses_old_selectors::<ListRecordsRequest>(&json!({}));
    refuses_old_selectors::<ReadyRecordsRequest>(&json!({}));
    refuses_old_selectors::<ProjectAddRequest>(&json!({"id": "forge"}));
    refuses_old_selectors::<OpenTaskRequest>(&json!({"body": "Work", "generated_by_ids": []}));
    refuses_old_selectors::<forge_records_rpc::CheckListRequest>(&json!({"record": 7}));
}

fn rejects_obsolete_classification<T: DeserializeOwned + Serialize>(valid: &Value) {
    let request: T = serde_json::from_value(valid.clone()).unwrap();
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
                serde_json::from_value::<T>(invalid).is_err(),
                "obsolete {obsolete} must be rejected, not ignored"
            );
        }
    }
}

fn rejects_obsolete_owner_selector<T: DeserializeOwned + Serialize>(mut valid: Value) {
    valid["record"] = 7.into();
    let request: T = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(serde_json::to_value(request).unwrap()["record"], 7);
    for obsolete in ["task", "task_id"] {
        let mut with_alias = valid.clone();
        with_alias[obsolete] = 7.into();
        assert!(serde_json::from_value::<T>(with_alias.clone()).is_err());
        with_alias.as_object_mut().unwrap().remove("record");
        assert!(serde_json::from_value::<T>(with_alias).is_err());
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
        "body":"Describe any deliverable", "generated_by_ids":[]
    }));
    rejects_obsolete_classification::<OpenTaskUnderSpecRequest>(&json!({
        "body":"Describe any deliverable", "spec_id":1, "generated_by_ids":[]
    }));
    rejects_obsolete_classification::<OpenTaskUnderWayfinderRequest>(&json!({
        "body":"Describe any deliverable", "wayfinder_id":1, "generated_by_ids":[]
    }));
    rejects_obsolete_classification::<ListRecordsRequest>(&json!({}));
}

/// A Record carries its Scheme Version, and a link is `{kind, behaviour, from_id, to_id}`, read from
/// its dependent side: `parent_id` and `child_id` are gone.
#[test]
fn a_record_names_its_scheme_version_and_its_links_their_behaviour() {
    use forge_records_app::{
        Record, RecordRelationship, RecordRelationshipKind, RecordStatus, RecordType,
        scheme::SchemeVersionId,
    };
    use forge_records_rpc::{RecordRelationshipResponse, RecordResponse};
    let record = Record {
        id: 49,
        record_type: RecordType::Task,
        scheme: SchemeVersionId::default_1(),
        body: "Work".into(),
        project_scope: vec![],
        status: RecordStatus::Open,
        completion_resolution: None,
        relationships: vec![RecordRelationship::new(
            RecordRelationshipKind::ChildOf,
            49,
            42,
        )],
        checkout: None,
    };

    let sent = serde_json::to_value(RecordResponse::from(record)).unwrap();

    assert_eq!(sent["scheme"], json!({"name": "default", "version": 1}));
    assert_eq!(
        sent["relationships"],
        json!([{"kind": "child-of", "behaviour": "tree", "from_id": 49, "to_id": 42}])
    );
    let old = json!({
        "kind": "child-of", "behaviour": "tree", "from_id": 49, "to_id": 42,
        "parent_id": 42, "child_id": 49,
    });
    assert!(serde_json::from_value::<RecordRelationshipResponse>(old).is_err());
    let mut unpinned = sent.clone();
    unpinned.as_object_mut().unwrap().remove("scheme");
    assert!(serde_json::from_value::<RecordResponse>(unpinned).is_err());
    assert!(serde_json::from_value::<RecordResponse>(sent).is_ok());
}
