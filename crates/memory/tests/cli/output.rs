//! Usage, help, the version and the JSON error.
use crate::support::World;
use serde_json::{Value, json};

#[test]
fn wrong_usage_exits_2_on_standard_error() {
    let world = World::without_daemon();
    for args in [
        &[][..],
        &["nonsense"],
        &["project"],
        &["project", "add"],
        &["project", "add", "a", "b", "c"],
        &["project", "list", "extra"],
        &["project", "remove"],
        &["daemon"],
        &["daemon", "run", "--socket", "x"],
        &["contract"],
    ] {
        let usage = world.person().run(args).failed(2);
        assert!(
            usage.starts_with("forge-memory: usage: "),
            "{args:?}: {usage}"
        );
    }
}

#[test]
fn wrong_usage_with_json_prints_the_json_error_too() {
    let world = World::without_daemon();
    let ran = world.person().run(&["project", "--json", "nonsense"]);
    let message = ran.refused_json(2, "usage");
    assert!(message.contains("nonsense"), "{message}");
}

#[test]
fn help_is_not_a_failure_and_names_forge_memory() {
    let world = World::without_daemon();
    let help = world.person().run(&["--help"]).ok();
    assert!(
        help.contains("Usage: forge-memory [OPTIONS] <COMMAND>"),
        "{help}"
    );
    for command in [
        "add", "show", "list", "edit", "confirm", "remove", "index", "project", "daemon",
        "contract", "--json",
    ] {
        assert!(help.contains(command), "{command}: {help}");
    }
    let help = world.person().run(&["project", "add", "--help"]).ok();
    assert!(help.contains("Usage: forge-memory project add"), "{help}");
    let help = world.person().run(&["daemon", "--help"]).ok();
    assert!(help.contains("run") && help.contains("status"), "{help}");
}

#[test]
fn the_version_names_version_commit_protocol_and_schema() {
    let world = World::without_daemon();
    let version = world.person().run(&["--version"]).ok();
    let words: Vec<&str> = version.split_whitespace().collect();
    assert_eq!(
        [words[0], words[1], words[3], words[5]],
        ["forge-memory", "0.1.0", "protocol", "schema"]
    );
    assert_eq!([words[4], words[6]], ["1", "1"]);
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
    person.json(&["add", "--summary", "fact", "--no-projects"]);
    person.json(&["show", "1"]);
    person.json(&["list"]);
    person.json(&["edit", "1", "--no-body"]);
    person.json(&["confirm", "1"]);
    person.json(&["remove", "1"]);
    person.json(&["index"]);
    person.json(&["project", "add", "factory"]);
    person.json(&["project", "remove", "factory"]);
    person.json(&["daemon", "status"]);
    person.json(&["contract", "identity"]);
}
