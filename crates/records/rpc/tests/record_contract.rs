use forge_records_rpc::{ListRecordsRequest, OpenRecordRequest};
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
    // Changed: one `record.open` replaces the typed opens, and takes no generators.
    refuses_old_selectors::<OpenRecordRequest>(
        &json!({"record_type": "task", "body": "Work", "project_scope": []}),
    );
    refuses_old_selectors::<forge_records_rpc::CheckListRequest>(&json!({"record": 7}));
    refuses_old_selectors::<forge_records_rpc::RecordProjectRequest>(
        &json!({"record": 7, "project": "forge"}),
    );
}

fn rejects_obsolete_classification<T: DeserializeOwned + Serialize>(valid: &Value) {
    rejects_obsolete_fields::<T>(valid, &["task_kind", "kind"]);
}

fn rejects_obsolete_fields<T: DeserializeOwned + Serialize>(valid: &Value, fields: &[&str]) {
    let request: T = serde_json::from_value(valid.clone()).unwrap();
    assert!(
        serde_json::to_value(request)
            .unwrap()
            .get("task_kind")
            .is_none()
    );
    for obsolete in fields {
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

/// Checkout is a Capability of any type that turns it on, so it names a `record`, not a `task`.
#[test]
fn a_checkout_names_its_record_not_a_task() {
    rejects_obsolete_owner_selector::<forge_records_rpc::CheckoutSetRequest>(
        json!({"machine":"m","path":"/a","replace":false}),
    );
    rejects_obsolete_owner_selector::<forge_records_rpc::CheckoutClearRequest>(json!({}));
}

/// The answers to a Checkout or Project Scope change name the Record's type, and take no field that
/// they don't declare.
#[test]
fn a_change_answer_requires_the_records_type_and_refuses_unknown_fields() {
    fn strict<T: DeserializeOwned + Serialize>(answer: &Value) {
        let read: T = serde_json::from_value(answer.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), *answer);
        let mut untyped = answer.clone();
        untyped.as_object_mut().unwrap().remove("record_type");
        assert!(serde_json::from_value::<T>(untyped).is_err());
        let mut extended = answer.clone();
        extended["title"] = "Work".into();
        assert!(serde_json::from_value::<T>(extended).is_err());
    }
    strict::<forge_records_rpc::CheckoutChangedResponse>(
        &json!({"record":7,"record_type":"task","checkout":{"machine":"m","path":"/a"},"changed":true}),
    );
    strict::<forge_records_rpc::ProjectScopeChangedResponse>(
        &json!({"record":7,"record_type":"spec","project_scope":["forge"],"changed":true}),
    );
}

#[test]
fn record_creation_and_discovery_reject_removed_classification_inputs() {
    // Changed: the typed open requests are gone, and `kind` of `record.open` is now the `tree` Kind
    // of the link.
    rejects_obsolete_fields::<OpenRecordRequest>(
        &json!({"record_type":"task", "body":"Describe any deliverable", "project_scope":[]}),
        &["task_kind"],
    );
    rejects_obsolete_classification::<ListRecordsRequest>(&json!({}));
}

/// One `record.open {record_type, parent_id?, kind?, project_scope?, body}` opens every type; the
/// typed opens' parent and generator fields are refused.
#[test]
fn one_open_request_takes_a_type_an_optional_parent_kind_and_scope() {
    let top: OpenRecordRequest = serde_json::from_value(
        json!({"record_type":"spec", "project_scope":["forge"], "body":"Plan"}),
    )
    .unwrap();
    assert_eq!(top.parent_id, None);
    assert_eq!(top.project_scope, Some(vec!["forge".to_owned()]));
    let child: OpenRecordRequest = serde_json::from_value(
        json!({"record_type":"task", "parent_id":42, "kind":"child-of", "body":"Work"}),
    )
    .unwrap();
    assert_eq!(
        (
            child.parent_id,
            child.kind.as_deref(),
            child.project_scope.as_ref()
        ),
        (Some(42), Some("child-of"), None)
    );
    assert_eq!(
        serde_json::to_value(&child).unwrap(),
        json!({"record_type":"task", "parent_id":42, "kind":"child-of", "body":"Work"})
    );
    rejects_obsolete_fields::<OpenRecordRequest>(
        &json!({"record_type":"task", "parent_id":42, "body":"Work"}),
        &["generated_by_ids", "spec_id", "wayfinder_id", "project"],
    );
    assert!(serde_json::from_value::<OpenRecordRequest>(json!({"body":"Work"})).is_err());
}

/// A Record carries its Scheme Version, and a link is read from its dependent side, with the type
/// and title of both its ends: `parent_id` and `child_id` are gone.
#[test]
fn a_record_names_its_scheme_version_and_its_links_their_behaviour() {
    use forge_records_app::{
        NamedRecord, Record, RecordRelationship, RecordRelationshipKind, RecordStatus, RecordType,
        scheme::{Behaviour, SchemeDefinition, SchemeVersionId},
    };
    use forge_records_rpc::{RecordRelationshipResponse, RecordResponse};
    let record = Record {
        id: 49,
        // Changed by ADR-0018: a Record Type is a validated name, and a Record carries its type
        // as its version declares it, whose Capabilities its JSON carries.
        record_type: RecordType::new("task").unwrap(),
        scheme: SchemeVersionId::default_1(),
        declared_type: SchemeDefinition::default_1()
            .record_type(&RecordType::new("task").unwrap())
            .cloned()
            .unwrap(),
        body: "Work".into(),
        project_scope: vec![],
        status: RecordStatus::Open,
        completion_resolution: None,
        // Changed: a Kind is a name, and a link carries its Behaviour.
        relationships: vec![RecordRelationship::new(
            RecordRelationshipKind::new("child-of").unwrap(),
            Behaviour::Tree,
            NamedRecord::new(49, RecordType::new("task").unwrap(), "Work"),
            NamedRecord::new(42, RecordType::new("spec").unwrap(), "# Plan\n\nWhy."),
        )],
        checkout: None,
    };

    let sent = serde_json::to_value(RecordResponse::from(record)).unwrap();

    assert_eq!(sent["scheme"], json!({"name": "default", "version": 1}));
    assert_eq!(
        sent["capabilities"],
        json!(["checks", "findings", "checkout"])
    );
    assert_eq!(
        sent["relationships"],
        // Changed: a link has the type and title of both its ends.
        json!([{
            "kind": "child-of", "behaviour": "tree",
            "from_id": 49, "from_type": "task", "from_title": "Work",
            "to_id": 42, "to_type": "spec", "to_title": "Plan",
        }])
    );
    let link = sent["relationships"][0].clone();
    assert!(serde_json::from_value::<RecordRelationshipResponse>(link.clone()).is_ok());
    for (unknown, value) in [
        ("parent_id", json!(42)),
        ("child_id", json!(49)),
        ("to_status", json!("open")),
    ] {
        let mut extended = link.clone();
        extended[unknown] = value;
        assert!(
            serde_json::from_value::<RecordRelationshipResponse>(extended).is_err(),
            "{unknown}"
        );
    }
    for missing in ["from_type", "from_title", "to_type", "to_title"] {
        let mut old = link.clone();
        old.as_object_mut().unwrap().remove(missing);
        assert!(
            serde_json::from_value::<RecordRelationshipResponse>(old).is_err(),
            "{missing}"
        );
    }
    let mut unpinned = sent.clone();
    unpinned.as_object_mut().unwrap().remove("scheme");
    assert!(serde_json::from_value::<RecordResponse>(unpinned).is_err());
    assert!(serde_json::from_value::<RecordResponse>(sent).is_ok());
}

/// An entry of `blockers` is named in full, and nothing else is let through.
#[test]
fn a_blockers_entry_has_exactly_an_id_a_type_and_a_title() {
    use forge_records_rpc::BlockerResponse;
    let blocker = json!({"id": 41, "record_type": "task", "title": "Add the parser"});
    let read: BlockerResponse = serde_json::from_value(blocker.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), blocker);
    let mut extended = blocker.clone();
    extended["status"] = json!("open");
    assert!(serde_json::from_value::<BlockerResponse>(extended).is_err());
    for missing in ["id", "record_type", "title"] {
        let mut old = blocker.clone();
        old.as_object_mut().unwrap().remove(missing);
        assert!(
            serde_json::from_value::<BlockerResponse>(old).is_err(),
            "{missing}"
        );
    }
}
