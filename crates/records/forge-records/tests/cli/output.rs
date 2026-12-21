//! Usage, help, the version and the JSON error.
use crate::support::World;
use serde_json::{Value, json};

#[test]
fn wrong_usage_exits_2_on_standard_error() {
    let world = World::without_daemon();
    for args in [
        &[][..],
        &["nonsense"],
        &["record"],
        &["record", "show"],
        &["record", "show", "1", "extra"],
        &["status"],
        &["record", "list", "--server-url", "http://127.0.0.1:1/rpc"],
        &["daemon"],
        &["daemon", "run", "--bind-addr", "127.0.0.1:45003"],
        &["daemon", "run", "--managed"],
        &["--build-info"],
        &["contract"],
    ] {
        let usage = world.person().run(args).failed(2);
        assert!(
            usage.starts_with("forge-records: usage: "),
            "{args:?}: {usage}"
        );
    }
}

#[test]
fn wrong_usage_with_json_prints_the_json_error_too() {
    let world = World::without_daemon();
    let ran = world.person().run(&["record", "--json", "nonsense"]);
    let message = ran.refused_json(2, "usage");
    assert!(message.contains("nonsense"), "{message}");
}

#[test]
fn help_is_not_a_failure_and_names_forge_records() {
    let world = World::without_daemon();
    let help = world.person().run(&["--help"]).ok();
    assert!(
        help.contains("Usage: forge-records [OPTIONS] <COMMAND>"),
        "{help}"
    );
    for command in ["record", "project", "daemon", "contract", "--json"] {
        assert!(help.contains(command), "{command}: {help}");
    }
    let help = world.person().run(&["daemon", "--help"]).ok();
    assert!(help.contains("run") && help.contains("status"), "{help}");
    let help = world.person().run(&["contract", "--help"]).ok();
    assert!(help.contains("identity"), "{help}");
}

#[test]
fn the_version_names_version_commit_protocol_and_schema() {
    let world = World::without_daemon();
    let version = world.person().run(&["--version"]).ok();
    let words: Vec<&str> = version.split_whitespace().collect();
    assert_eq!(
        [words[0], words[1], words[3], words[5]],
        ["forge-records", "0.1.0", "protocol", "schema"]
    );
    // Changed by "How do existing Records and skills move to default@1?" (issue 09): schema 3 pins
    // Records to a Scheme Version, and Record payloads changed shape, so the protocol is 3.
    assert_eq!([words[4], words[6]], ["3", "3"]);
    assert_eq!(words.len(), 7, "{version}");
    // Without Git the commit is unknown, which is not this repository's case.
    assert!(words[2].len() == 7 && words[2].bytes().all(|byte| byte.is_ascii_hexdigit()));
}

#[test]
fn every_command_accepts_json_before_or_after_its_name() {
    let world = World::new();
    let person = world.person();
    for args in [
        &["--json", "project", "list"][..],
        &["project", "--json", "list"],
        &["project", "list", "--json"],
    ] {
        let listed: Value = serde_json::from_str(&person.run(args).ok()).unwrap();
        assert_eq!(listed, json!({"projects": []}));
    }
    person.json(&["daemon", "status"]);
    person.json(&["contract", "identity"]);
}

#[test]
fn a_refusal_names_its_word_on_standard_error_and_in_the_json_error() {
    let world = World::new();
    let person = world.person();
    let message = person
        .run(&["record", "show", "1", "--json"])
        .refused_json(1, "record-not-found");
    assert_eq!(message, "Record 1 does not exist");
    person
        .run(&["record", "show", "1"])
        .refused(1, "record-not-found");
}
