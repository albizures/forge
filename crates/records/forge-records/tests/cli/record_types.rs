//! What a Record may do comes from its type in its own Scheme Version (ADR-0018). On `default@1`
//! everything behaves as before; these tests pin the words and outputs that the Scheme changed.
use crate::support::Board;
use serde_json::{Value, json};

// Changed by "Registering and inspecting Schemes" (issue 15): `default@2` is a Scheme file that
// `scheme register` registers, no longer a row written behind the daemon's back.
/// `default@2`: a bare `generic`, which turns no Capability on.
const BARE_GENERIC: &str = r#"
scheme = "default"

[types.generic]
ready = "never"
"#;

#[test]
fn every_record_carries_the_capabilities_of_its_type() {
    let world = Board::new();
    let task = world.task("Work");
    let spec = world.spec("Plan");
    assert_eq!(
        world.show(&task)["capabilities"],
        json!(["checks", "findings", "checkout"])
    );
    assert_eq!(
        world.show(&spec)["capabilities"],
        json!(["checks", "findings"])
    );
    let listed = world.json(&["record", "list"]);
    for record in listed["records"].as_array().unwrap() {
        assert!(record["capabilities"].is_array(), "{record}");
    }
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`.
    let opened = world.json(&[
        "record",
        "open",
        "--type",
        "task",
        "--body",
        "More",
        "--no-projects",
    ]);
    assert_eq!(
        opened["capabilities"],
        json!(["checks", "findings", "checkout"])
    );
    // People never see Capabilities.
    let shown = String::from_utf8(world.human(&["record", "show", &task]).stdout).unwrap();
    assert!(!shown.contains("capabilit"), "{shown}");
    world.stop();
}

#[test]
fn list_by_type_takes_any_name_some_version_declares() {
    let world = Board::new();
    let task = world.task("Work");
    world.spec("Plan");
    let listed = world.json(&["record", "list", "--type", "task"]);
    let ids: Vec<&Value> = listed["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| &record["id"])
        .collect();
    assert_eq!(ids, [&json!(task.parse::<u64>().unwrap())]);
    let refused = world
        .caller()
        .run(&["record", "list", "--type", "epic"])
        .refused(1, "unknown-record-type");
    assert!(
        refused.starts_with("no Scheme Version on this Board declares epic"),
        "{refused}"
    );
    world.stop();
}

#[test]
fn ready_names_the_open_draft_parent_by_its_type() {
    let world = Board::new();
    let spec = world.spec("Draft plan");
    let task = world.under_spec(&spec, "Planned");
    let output = world.human(&["ready", "--blocked"]);
    let listed = String::from_utf8(output.stdout).unwrap();
    assert!(
        listed.contains(&format!(
            "task {task} (open) waiting for spec {spec} to start"
        )),
        "{listed}"
    );
    world.stop();
}

#[test]
fn ready_lists_each_type_by_its_ready_group() {
    let world = Board::new();
    let task = world.task("Work");
    let spec = world.spec("Plan");
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`, and a child with `--under`.
    let open = |record_type: &str, flags: &[&str]| {
        world.open(
            &[
                &["record", "open", "--type", record_type, "--body", "W"],
                flags,
            ]
            .concat(),
        )
    };
    let wayfinder = open("wayfinder", &["--no-projects"]);
    let grilling = open("grilling", &["--under", &wayfinder]);
    let initiative = open("initiative", &["--no-projects"]);
    world.generic("Never listed");
    let ready = |flags: &[&str]| -> Vec<String> {
        let mut args = vec!["ready"];
        args.extend_from_slice(flags);
        let mut ids: Vec<String> = world.json(&args)["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["record"]["id"].to_string())
            .collect();
        ids.sort();
        ids
    };
    let sorted = |mut ids: Vec<&String>| -> Vec<String> {
        ids.sort();
        ids.into_iter().cloned().collect()
    };
    assert_eq!(ready(&[]), sorted(vec![&task]));
    assert_eq!(ready(&["--include-hitl"]), sorted(vec![&task, &grilling]));
    assert_eq!(
        ready(&["--planning"]),
        sorted(vec![&task, &spec, &wayfinder, &initiative])
    );
    world.stop();
}

/// `default@2`: custom types in every Ready Group, and `brief`, a custom Draft Type.
const CUSTOM_READY: &str = r#"
scheme = "default"

[types.brief]
ready = "planning"
draft = true
[types.bug]
[types.review]
ready = "hitl"
[types.idea]
ready = "never"

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "brief" }]
"#;

#[test]
fn ready_follows_custom_ready_groups_and_draft_types() {
    let world = Board::new();
    world.register(CUSTOM_READY);
    let open = |record_type: &str, flags: &[&str]| {
        world.open(
            &[
                &["record", "open", "--type", record_type, "--body", "W"],
                flags,
            ]
            .concat(),
        )
    };
    let brief = open("brief", &["--no-projects"]);
    let planned = open("bug", &["--under", &brief]);
    let bug = open("bug", &["--no-projects"]);
    let review = open("review", &["--no-projects"]);
    open("idea", &["--no-projects"]);
    let ready = |flags: &[&str]| -> Vec<String> {
        let mut args = vec!["ready"];
        args.extend_from_slice(flags);
        let mut ids: Vec<String> = world.json(&args)["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["record"]["id"].to_string())
            .collect();
        ids.sort();
        ids
    };
    let sorted = |mut ids: Vec<String>| -> Vec<String> {
        ids.sort();
        ids
    };
    // `planned` waits for its Open Draft Type parent, and `idea` is never listed.
    assert_eq!(ready(&[]), std::slice::from_ref(&bug));
    assert_eq!(
        ready(&["--include-hitl"]),
        sorted(vec![bug.clone(), review.clone()])
    );
    assert_eq!(
        ready(&["--planning"]),
        sorted(vec![bug.clone(), brief.clone()])
    );
    let blocked = world.json(&["ready", "--blocked"]);
    let waiting = blocked["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["record"]["id"] == json!(planned.parse::<u64>().unwrap()))
        .unwrap_or_else(|| panic!("{blocked}"));
    assert_eq!(
        waiting["open_draft_parent"],
        json!({"id": brief.parse::<u64>().unwrap(), "record_type": "brief"})
    );
    let listed = String::from_utf8(world.human(&["ready", "--blocked"]).stdout).unwrap();
    assert!(
        listed.contains(&format!(
            "bug {planned} (open) waiting for brief {brief} to start"
        )),
        "{listed}"
    );
    world.start(&brief);
    assert_eq!(ready(&[]), sorted(vec![bug, planned]));
    world.stop();
}

#[test]
fn a_type_without_checks_or_findings_refuses_them_and_show_leaves_them_out() {
    let world = Board::new();
    let before = world.generic("On default@1");
    world.register(BARE_GENERIC);
    let bare = world.generic("On default@2");

    let shown = world.show(&bare);
    assert_eq!(shown["scheme"], json!({"name": "default", "version": 2}));
    assert_eq!(shown["capabilities"], json!([]));
    assert!(shown.get("checks").is_none(), "{shown}");
    assert!(shown.get("open_findings").is_none(), "{shown}");
    let human = String::from_utf8(world.human(&["record", "show", &bare]).stdout).unwrap();
    assert!(!human.contains("Open Findings"), "{human}");
    let refused = world.caller().run(&[
        "record",
        "check",
        "add",
        &bare,
        "--name",
        "Review",
        "--verdict",
        "pass",
        "--message",
        "Read it",
    ]);
    let message = refused.refused(1, "capability-not-enabled");
    assert!(
        message.starts_with("a generic on default@2 has no Checks"),
        "{message}"
    );
    world
        .caller()
        .run(&["record", "finding", "raise", &bare, "--message", "Breaks"])
        .refused(1, "capability-not-enabled");

    // A Record keeps the Capabilities of its own version.
    let kept = world.show(&before);
    assert_eq!(kept["capabilities"], json!(["checks", "findings"]));
    assert_eq!(kept["open_findings"], json!(0));
    world.json(&["record", "finding", "raise", &before, "--message", "Breaks"]);
    world.stop();
}
