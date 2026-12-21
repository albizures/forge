//! The wire shapes of the `scheme` methods and of a `scheme-refused` refusal (ADR-0018).
use forge_records_rpc::{
    SchemeListResponse, SchemeRefusedData, SchemeShowRequest, SchemeShowResponse, SchemeTextRequest,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

/// The payload round-trips unchanged, and an unknown field is refused.
fn exact<T: DeserializeOwned + Serialize>(valid: &Value) {
    let parsed: T = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(&serde_json::to_value(parsed).unwrap(), valid);
    let mut invalid = valid.clone();
    invalid["extra"] = true.into();
    assert!(serde_json::from_value::<T>(invalid).is_err(), "{valid}");
}

#[test]
fn requests_carry_the_file_text_or_name_a_version() {
    exact::<SchemeTextRequest>(&json!({"text": "scheme = \"default\"\n"}));
    exact::<SchemeShowRequest>(&json!({"name": "default", "version": 2}));
    let current: SchemeShowRequest = serde_json::from_value(json!({"name": "default"})).unwrap();
    assert_eq!(current.version, None);
}

#[test]
fn list_and_show_answer_every_field() {
    exact::<SchemeListResponse>(&json!({"versions": [{"name": "default", "version": 1,
        "registered_at": "2026-12-21T09:00:00.000Z", "built_in": true, "current": true,
        "open_records": 3}]}));
    exact::<SchemeShowResponse>(&json!({"name": "default", "version": 2,
        "registered_at": "2026-12-22T14:30:00.000Z", "built_in": false, "current": true,
        "definition": {"scheme": "default", "types": {"task": {"capabilities": [],
            "projects": "any", "ready": "work", "draft": false, "parent-required": false}},
            "kinds": {}},
        "canonical": "# default@2\nscheme = \"default\"\n", "source": "[types.task]\n"}));
}

#[test]
fn a_refused_scheme_carries_its_word_and_every_problem() {
    exact::<SchemeRefusedData>(&json!({"word": "scheme-refused", "problems": [
        {"word": "unknown-key", "location": "types.bug.colour",
         "message": "is not a key of a Scheme file"}]}));
}
