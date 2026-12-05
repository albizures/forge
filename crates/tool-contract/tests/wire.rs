use forge_tool_contract::{Identity, Status};

const COMMIT: &str = "4ac6832e0f1d2c3b4a5968778695a4b3c2d1e0f9";

fn identity() -> Identity {
    Identity {
        name: "broker".to_owned(),
        version: "0.4.0".to_owned(),
        commit: COMMIT.to_owned(),
        dirty: false,
        contract: 1,
    }
}

#[test]
fn identity_serializes_with_the_documented_fields() {
    let json = serde_json::to_string(&identity()).expect("serialize");
    assert_eq!(
        json,
        r#"{"name":"broker","version":"0.4.0","commit":"4ac6832e0f1d2c3b4a5968778695a4b3c2d1e0f9","dirty":false,"contract":1}"#
    );
}

#[test]
fn status_serializes_with_the_documented_fields() {
    let status = Status {
        identity: identity(),
        started: 1_764_892_800_123,
    };
    let json = serde_json::to_string(&status).expect("serialize");
    assert_eq!(
        json,
        r#"{"identity":{"name":"broker","version":"0.4.0","commit":"4ac6832e0f1d2c3b4a5968778695a4b3c2d1e0f9","dirty":false,"contract":1},"started":1764892800123}"#
    );
}

#[test]
fn identity_and_status_round_trip() {
    let parsed: Identity =
        serde_json::from_str(&serde_json::to_string(&identity()).expect("serialize"))
            .expect("parse");
    assert_eq!(parsed, identity());

    let status = Status {
        identity: identity(),
        started: 42,
    };
    let parsed: Status =
        serde_json::from_str(&serde_json::to_string(&status).expect("serialize")).expect("parse");
    assert_eq!(parsed, status);
}

#[test]
fn reads_the_documents_example() {
    let parsed: Identity = serde_json::from_str(
        r#"{"name": "broker", "version": "0.4.0", "commit": "4ac6832e0f1d2c3b4a5968778695a4b3c2d1e0f9", "dirty": false, "contract": 1}"#,
    )
    .expect("parse");
    assert_eq!(parsed, identity());
}

#[test]
fn unknown_fields_are_ignored() {
    let parsed: Status = serde_json::from_str(
        r#"{"identity":{"name":"broker","version":"0.4.0","commit":"4ac6832e0f1d2c3b4a5968778695a4b3c2d1e0f9","dirty":false,"contract":1,"features":["x"]},"started":7,"pid":99}"#,
    )
    .expect("parse");
    assert_eq!(
        parsed,
        Status {
            identity: identity(),
            started: 7
        }
    );
}

#[test]
fn missing_name_or_contract_is_a_parse_error() {
    let without_name =
        format!(r#"{{"version":"0.4.0","commit":"{COMMIT}","dirty":false,"contract":1}}"#);
    let without_contract =
        format!(r#"{{"name":"broker","version":"0.4.0","commit":"{COMMIT}","dirty":false}}"#);
    let error = serde_json::from_str::<Identity>(&without_name).unwrap_err();
    assert!(error.to_string().contains("`name`"), "{error}");
    let error = serde_json::from_str::<Identity>(&without_contract).unwrap_err();
    assert!(error.to_string().contains("`contract`"), "{error}");
}

#[test]
fn missing_commit_is_a_parse_error() {
    let without_commit = r#"{"name":"broker","version":"0.4.0","dirty":false,"contract":1}"#;
    assert!(serde_json::from_str::<Identity>(without_commit).is_err());
}

#[test]
fn status_without_identity_or_started_is_a_parse_error() {
    assert!(serde_json::from_str::<Status>(r#"{"started":7}"#).is_err());
    let without_started = format!(
        r#"{{"identity":{}}}"#,
        serde_json::to_string(&identity()).expect("serialize")
    );
    assert!(serde_json::from_str::<Status>(&without_started).is_err());
}

#[test]
fn identities_differing_in_any_field_are_unequal() {
    let base = identity();
    let variants = [
        Identity {
            name: "records".to_owned(),
            ..identity()
        },
        Identity {
            version: "0.4.1".to_owned(),
            ..identity()
        },
        Identity {
            commit: "0".repeat(40),
            ..identity()
        },
        Identity {
            dirty: true,
            ..identity()
        },
        Identity {
            contract: 2,
            ..identity()
        },
    ];
    for variant in variants {
        assert_ne!(variant, base);
    }
}
