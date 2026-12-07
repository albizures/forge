//! Checks and Findings as optional notes on any Record, through the real daemon and CLI.
//! They never refuse or change a lifecycle move; `done` only says how many are open or failing.
use crate::support::Board;
use serde_json::{Value, json};

fn ids(list: &Value) -> Vec<u64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_u64().unwrap())
        .collect()
}

impl Board {
    fn check(&self, record: &str, name: &str, verdict: &str, message: &str) -> u64 {
        self.json(&[
            "record",
            "check",
            "add",
            record,
            "--name",
            name,
            "--verdict",
            verdict,
            "--message",
            message,
        ])["id"]
            .as_u64()
            .unwrap()
    }

    fn raise(&self, record: &str, message: &str) -> u64 {
        self.json(&["record", "finding", "raise", record, "--message", message])["id"]
            .as_u64()
            .unwrap()
    }
}

#[test]
#[allow(clippy::too_many_lines)] // One story through the real CLI.
fn the_newest_check_of_a_name_is_current_and_deleting_it_brings_back_the_previous_one() {
    let world = Board::new();
    let task = world.task("New Task");
    let shown = world.show(&task);
    assert_eq!(shown["checks"], json!([]), "a new Record has no Checks");
    assert_eq!(shown["open_findings"], 0);

    let record = world.generic("Any Record Type");
    let first = world.json(&[
        "record",
        "check",
        "add",
        &record,
        "--name",
        "Review",
        "--verdict",
        "pass",
        "--message",
        "Looks right",
        "--author",
        "reviewer",
    ]);
    assert_eq!(first["name"], "Review");
    assert_eq!(first["verdict"], "pass");
    assert_eq!(first["message"], "Looks right");
    assert_eq!(first["author"], "reviewer");
    assert_eq!(first["record_id"].to_string(), record);
    let first = first["id"].as_u64().unwrap();
    let second = world.check(&record, "  review ", "fail", "Missed a case");
    let other = world.check(&record, "Tests", "pass", "Green");

    let list = world.json(&["record", "check", "list", &record]);
    assert_eq!(ids(&list), [other, second, first], "newest first");
    assert_eq!(list[1]["author"], Value::Null);
    let shown = world.show(&record);
    assert_eq!(
        shown["checks"],
        json!([
            {"name": "review", "verdict": "fail", "check_id": second},
            {"name": "Tests", "verdict": "pass", "check_id": other},
        ])
    );

    let deleted = world.json(&["record", "check", "delete", &second.to_string()]);
    assert_eq!(deleted["id"], second);
    let updates = world.updates(&record);
    assert_eq!(updates[0]["kind"], "check-deleted");
    assert_eq!(updates[0]["check_id"], second);
    assert_eq!(updates[1]["kind"], "check-added");
    assert_eq!(updates[1]["check_id"], other);
    let shown = world.show(&record);
    assert_eq!(shown["checks"][0]["verdict"], "pass");
    assert_eq!(shown["checks"][0]["check_id"], first);
    assert_eq!(
        ids(&world.json(&["record", "check", "list", &record])),
        [other, first]
    );

    // IDs are never reused, even after the newest Check is deleted.
    world.json(&["record", "check", "delete", &other.to_string()]);
    let next = world.check(&record, "Tests", "pass", "Again");
    assert!(next > other, "{next} reuses {other}");

    let refused = world.refused(&["record", "check", "delete", &other.to_string()]);
    assert!(refused.contains("check-not-found"), "{refused}");
    for invalid in [
        &["--name", " ", "--verdict", "pass", "--message", "Text"][..],
        &["--name", "Review", "--verdict", "pass", "--message", " "][..],
        &[
            "--name",
            "Review",
            "--verdict",
            "pass",
            "--message",
            "Text",
            "--author",
            " ",
        ][..],
    ] {
        let mut args = vec!["record", "check", "add", &record];
        args.extend_from_slice(invalid);
        let refused = world.refused(&args);
        assert!(refused.contains("invalid-check"), "{refused}");
    }
    let output = world.forge(&[
        "record",
        "check",
        "add",
        &record,
        "--name",
        "Review",
        "--verdict",
        "pending",
        "--message",
        "Text",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop();
}

#[test]
#[allow(clippy::too_many_lines)] // One story through the real CLI.
fn findings_are_resolved_and_reopened_with_an_explanation_and_never_deleted() {
    let world = Board::new();
    let record = world.task("Reviewed");
    let raised = world.json(&[
        "record",
        "finding",
        "raise",
        &record,
        "--message",
        "Breaks on empty input",
        "--author",
        "reviewer",
    ]);
    assert_eq!(raised["state"], "open");
    assert_eq!(raised["message"], "Breaks on empty input");
    assert_eq!(raised["author"], "reviewer");
    let first = raised["id"].as_u64().unwrap();
    let second = world.raise(&record, "Typo");
    assert_eq!(world.show(&record)["open_findings"], 2);

    let id = first.to_string();
    let refused = world.refused(&["record", "finding", "resolve", &id, "--message", " "]);
    assert!(refused.contains("invalid-finding"), "{refused}");
    let refused = world.refused(&["record", "finding", "reopen", &id, "--message", "Again"]);
    assert!(refused.contains("finding-open"), "{refused}");
    let resolved = world.json(&[
        "record",
        "finding",
        "resolve",
        &id,
        "--message",
        "Fixed in abc",
        "--author",
        "dev",
    ]);
    assert_eq!(resolved["state"], "resolved");
    let refused = world.refused(&["record", "finding", "resolve", &id, "--message", "Again"]);
    assert!(refused.contains("finding-resolved"), "{refused}");
    assert_eq!(world.show(&record)["open_findings"], 1);

    let list = world.json(&["record", "finding", "list", &record]);
    assert_eq!(ids(&list), [second, first], "newest first");
    let actions: Vec<_> = list[1]["activities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["action"].clone(),
                a["message"].clone(),
                a["author"].clone(),
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            (json!("resolve"), json!("Fixed in abc"), json!("dev")),
            (
                json!("raise"),
                json!("Breaks on empty input"),
                json!("reviewer")
            ),
        ]
    );
    let open = world.json(&["record", "finding", "list", &record, "--open"]);
    assert_eq!(ids(&open), [second]);

    world.json(&[
        "record",
        "finding",
        "reopen",
        &id,
        "--message",
        "Still breaks",
    ]);
    assert_eq!(world.show(&record)["open_findings"], 2);
    let kinds: Vec<_> = world
        .updates(&record)
        .iter()
        .take(4)
        .map(|u| (u["kind"].clone(), u["finding_id"].clone()))
        .collect();
    assert_eq!(
        kinds,
        [
            (json!("finding-reopened"), json!(first)),
            (json!("finding-resolved"), json!(first)),
            (json!("finding-raised"), json!(second)),
            (json!("finding-raised"), json!(first)),
        ]
    );
    // Findings are never deleted.
    let output = world.forge(&["record", "finding", "delete", &id]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop();
}

#[test]
fn notes_never_refuse_a_move_and_done_says_what_is_open_or_failing() {
    let world = Board::new();
    let task = world.task("Noted");
    world.check(&task, "Review", "fail", "Not yet");
    world.raise(&task, "Open problem");
    world.start(&task);
    world.json(&["record", "reopen", &task, "--message", "Put down"]);
    world.start(&task);
    let output = world.forge(&["record", "done", &task, "--message", "Shipped"]);
    // The global --json flag is set by the harness; run the human form directly.
    assert!(output.status.success(), "{output:?}");
    let human = world.human(&["record", "reopen", &task, "--message", "Again"]);
    assert!(human.status.success(), "{human:?}");
    let human = world.human(&["record", "done", &task, "--message", "Shipped"]);
    assert!(human.status.success(), "{human:?}");
    let stdout = String::from_utf8_lossy(&human.stdout);
    let warnings: Vec<_> = stdout
        .lines()
        .filter(|line| line.contains("open Finding"))
        .collect();
    assert_eq!(
        warnings,
        ["Done with 1 open Finding and 1 failing Check."],
        "{stdout}"
    );

    // Notes work at Done too, and a passing Check with no open Finding prints nothing.
    world.check(&task, "review", "pass", "Now fine");
    let finding = world.json(&["record", "finding", "list", &task])[0]["id"].to_string();
    world.json(&[
        "record",
        "finding",
        "resolve",
        &finding,
        "--message",
        "Fixed",
    ]);
    let shown = world.human(&["record", "show", &task]);
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(shown.contains("Open Findings: 0"), "{shown}");
    assert!(shown.contains("Check review: pass"), "{shown}");
    world.json(&["record", "reopen", &task, "--message", "Last time"]);
    let human = world.human(&["record", "done", &task, "--message", "Shipped"]);
    assert!(human.status.success(), "{human:?}");
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(!stdout.contains("open Finding"), "{stdout}");
    world.stop();
}

#[test]
fn old_check_finding_and_template_commands_are_gone_from_the_cli_and_the_rpc() {
    let world = Board::new();
    for command in [
        &["record", "check", "show", "1", "1"][..],
        &["record", "check", "begin", "1"][..],
        &["record", "check", "outcome", "1"][..],
        &["record", "check", "work", "1"][..],
        &["record", "check", "invalidate-work", "1"][..],
        &["record", "check", "assess", "1", "1"][..],
        &["record", "check", "invalidate", "1", "1"][..],
        &["record", "finding", "show", "1", "1"][..],
        &["record", "finding", "respond", "1", "1"][..],
        &["record", "finding", "dismiss", "1", "1"][..],
        &["record", "finding", "amend", "1", "1"][..],
        &["record", "finding", "note", "1", "1"][..],
        &["record", "finding", "assign-verification", "1", "1"][..],
        &["project", "check-template", "show"][..],
        &[
            "task",
            "under-spec",
            "--spec",
            "1",
            "--body",
            "x",
            "--expected-template-version",
            "1",
        ][..],
    ] {
        let output = world.forge(command);
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
    }
    for method in [
        "record_projectCheckTemplateShow",
        "record_projectCheckTemplateSet",
        "record_recordFindingList",
        "record_recordFindingShow",
        "record_recordFindingRaise",
        "record_recordFindingResolve",
        "record_recordFindingMutate",
        "record_recordWorkState",
        "record_recordAttemptBegin",
        "record_recordOutcomeSubmit",
        "record_recordWorkInvalidate",
        "record_recordCheckList",
        "record_recordCheckShow",
        "record_recordCheckAssess",
        "record_recordCheckInvalidate",
    ] {
        let error = world.rpc(method, json!({}));
        let jsonrpsee::core::client::Error::Call(error) = error else {
            panic!("{method}: {error}");
        };
        assert_eq!(
            error.code(),
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    world.stop();
}
