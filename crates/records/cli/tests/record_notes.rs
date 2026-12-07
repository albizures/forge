//! Checks and Findings as optional notes on any Record, through the real daemon and CLI.
//! They never refuse or change a lifecycle move; `done` only says how many are open or failing.
#[path = "support/daemon.rs"]
mod daemon;

#[path = "support/world.rs"]
mod world;

use daemon::RunningDaemon;
use serde_json::{Value, json};
use std::process::Command;
use world::World;

fn ids(list: &Value) -> Vec<u64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_u64().unwrap())
        .collect()
}

impl World {
    async fn check(&self, record: &str, name: &str, verdict: &str, message: &str) -> u64 {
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
        ])
        .await["id"]
            .as_u64()
            .unwrap()
    }

    async fn raise(&self, record: &str, message: &str) -> u64 {
        self.json(&["record", "finding", "raise", record, "--message", message])
            .await["id"]
            .as_u64()
            .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::too_many_lines)] // One story through the real CLI.
async fn the_newest_check_of_a_name_is_current_and_deleting_it_brings_back_the_previous_one() {
    let world = World::new().await;
    let task = world.task("New Task").await;
    let shown = world.show(&task).await;
    assert_eq!(shown["checks"], json!([]), "a new Record has no Checks");
    assert_eq!(shown["open_findings"], 0);

    let record = world.generic("Any Record Type").await;
    let first = world
        .json(&[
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
        ])
        .await;
    assert_eq!(first["name"], "Review");
    assert_eq!(first["verdict"], "pass");
    assert_eq!(first["message"], "Looks right");
    assert_eq!(first["author"], "reviewer");
    assert_eq!(first["record_id"].to_string(), record);
    let first = first["id"].as_u64().unwrap();
    let second = world
        .check(&record, "  review ", "fail", "Missed a case")
        .await;
    let other = world.check(&record, "Tests", "pass", "Green").await;

    let list = world.json(&["record", "check", "list", &record]).await;
    assert_eq!(ids(&list), [other, second, first], "newest first");
    assert_eq!(list[1]["author"], Value::Null);
    let shown = world.show(&record).await;
    assert_eq!(
        shown["checks"],
        json!([
            {"name": "review", "verdict": "fail", "check_id": second},
            {"name": "Tests", "verdict": "pass", "check_id": other},
        ])
    );

    let deleted = world
        .json(&["record", "check", "delete", &second.to_string()])
        .await;
    assert_eq!(deleted["id"], second);
    let updates = world.updates(&record).await;
    assert_eq!(updates[0]["kind"], "check-deleted");
    assert_eq!(updates[0]["check_id"], second);
    assert_eq!(updates[1]["kind"], "check-added");
    assert_eq!(updates[1]["check_id"], other);
    let shown = world.show(&record).await;
    assert_eq!(shown["checks"][0]["verdict"], "pass");
    assert_eq!(shown["checks"][0]["check_id"], first);
    assert_eq!(
        ids(&world.json(&["record", "check", "list", &record]).await),
        [other, first]
    );

    // IDs are never reused, even after the newest Check is deleted.
    world
        .json(&["record", "check", "delete", &other.to_string()])
        .await;
    let next = world.check(&record, "Tests", "pass", "Again").await;
    assert!(next > other, "{next} reuses {other}");

    let refused = world
        .refused(&["record", "check", "delete", &other.to_string()])
        .await;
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
        let refused = world.refused(&args).await;
        assert!(refused.contains("invalid-check"), "{refused}");
    }
    let output = world
        .forge(&[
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
        ])
        .await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::too_many_lines)] // One story through the real CLI.
async fn findings_are_resolved_and_reopened_with_an_explanation_and_never_deleted() {
    let world = World::new().await;
    let record = world.task("Reviewed").await;
    let raised = world
        .json(&[
            "record",
            "finding",
            "raise",
            &record,
            "--message",
            "Breaks on empty input",
            "--author",
            "reviewer",
        ])
        .await;
    assert_eq!(raised["state"], "open");
    assert_eq!(raised["message"], "Breaks on empty input");
    assert_eq!(raised["author"], "reviewer");
    let first = raised["id"].as_u64().unwrap();
    let second = world.raise(&record, "Typo").await;
    assert_eq!(world.show(&record).await["open_findings"], 2);

    let id = first.to_string();
    let refused = world
        .refused(&["record", "finding", "resolve", &id, "--message", " "])
        .await;
    assert!(refused.contains("invalid-finding"), "{refused}");
    let refused = world
        .refused(&["record", "finding", "reopen", &id, "--message", "Again"])
        .await;
    assert!(refused.contains("finding-open"), "{refused}");
    let resolved = world
        .json(&[
            "record",
            "finding",
            "resolve",
            &id,
            "--message",
            "Fixed in abc",
            "--author",
            "dev",
        ])
        .await;
    assert_eq!(resolved["state"], "resolved");
    let refused = world
        .refused(&["record", "finding", "resolve", &id, "--message", "Again"])
        .await;
    assert!(refused.contains("finding-resolved"), "{refused}");
    assert_eq!(world.show(&record).await["open_findings"], 1);

    let list = world.json(&["record", "finding", "list", &record]).await;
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
    let open = world
        .json(&["record", "finding", "list", &record, "--open"])
        .await;
    assert_eq!(ids(&open), [second]);

    world
        .json(&[
            "record",
            "finding",
            "reopen",
            &id,
            "--message",
            "Still breaks",
        ])
        .await;
    assert_eq!(world.show(&record).await["open_findings"], 2);
    let kinds: Vec<_> = world
        .updates(&record)
        .await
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
    let output = world.forge(&["record", "finding", "delete", &id]).await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn notes_never_refuse_a_move_and_done_says_what_is_open_or_failing() {
    let world = World::new().await;
    let task = world.task("Noted").await;
    world.check(&task, "Review", "fail", "Not yet").await;
    world.raise(&task, "Open problem").await;
    world.start(&task).await;
    world
        .json(&["record", "reopen", &task, "--message", "Put down"])
        .await;
    world.start(&task).await;
    let output = world
        .forge(&["record", "done", &task, "--message", "Shipped"])
        .await;
    // The global --json flag is set by the harness; run the human form directly.
    assert!(output.status.success(), "{output:?}");
    let human = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "reopen", &task, "--message", "Again"])
        .args([
            "--workspace",
            "test",
            "--server-url",
            &world.daemon.rpc_url(),
        ])
        .output()
        .unwrap();
    assert!(human.status.success(), "{human:?}");
    let human = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "done", &task, "--message", "Shipped"])
        .args([
            "--workspace",
            "test",
            "--server-url",
            &world.daemon.rpc_url(),
        ])
        .output()
        .unwrap();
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
    world.check(&task, "review", "pass", "Now fine").await;
    let finding = world.json(&["record", "finding", "list", &task]).await[0]["id"].to_string();
    world
        .json(&[
            "record",
            "finding",
            "resolve",
            &finding,
            "--message",
            "Fixed",
        ])
        .await;
    let shown = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "show", &task])
        .args([
            "--workspace",
            "test",
            "--server-url",
            &world.daemon.rpc_url(),
        ])
        .output()
        .unwrap();
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(shown.contains("Open Findings: 0"), "{shown}");
    assert!(shown.contains("Check review: pass"), "{shown}");
    world
        .json(&["record", "reopen", &task, "--message", "Last time"])
        .await;
    let human = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "done", &task, "--message", "Shipped"])
        .args([
            "--workspace",
            "test",
            "--server-url",
            &world.daemon.rpc_url(),
        ])
        .output()
        .unwrap();
    assert!(human.status.success(), "{human:?}");
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(!stdout.contains("open Finding"), "{stdout}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn old_check_finding_and_template_commands_are_gone_from_the_cli_and_the_rpc() {
    let world = World::new().await;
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
        let output = world.forge(command).await;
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
        let error = world.rpc(method, json!({})).await;
        let jsonrpsee::core::client::Error::Call(error) = error else {
            panic!("{method}: {error}");
        };
        assert_eq!(
            error.code(),
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    world.stop().await;
}

fn migrated() -> (tempfile::TempDir, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().join("store.sqlite");
    let c = rusqlite::Connection::open(&store).unwrap();
    c.execute_batch(include_str!("../../store/src/upgrade/schema20.sql"))
        .unwrap();
    c.execute_batch(include_str!(
        "../../store/tests/fixtures/schema20_synthetic.sql"
    ))
    .unwrap();
    drop(c);
    forge_records_store::upgrade::migrate(&store).unwrap();
    (root, store)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn past_checks_and_findings_read_back_after_the_upgrade() {
    let (root, store) = migrated();
    let daemon = RunningDaemon::start(&store, root.path()).await;
    let url = daemon.rpc_url();
    let forge = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_forge"))
            .args(args)
            .args(["--workspace", "main", "--server-url", &url, "--json"])
            .output()
            .unwrap();
        (
            output.status.success(),
            serde_json::from_slice::<Value>(&output.stdout).unwrap_or(Value::Null),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    // The newest Implementation Check was invalidated: no current verdict.
    let (_, shown, _) = forge(&["record", "show", "2"]);
    assert_eq!(
        shown["checks"],
        json!([{"name": "Implementation", "verdict": null, "check_id": 2}])
    );
    assert_eq!(shown["open_findings"], 2);
    let (_, checks, _) = forge(&["record", "check", "list", "2"]);
    assert_eq!(ids(&checks), [2, 1], "never-assessed Checks are dropped");
    assert_eq!(checks[1]["author"], "agent");
    assert_eq!(checks[1]["message"], "Looks good");
    assert_eq!(checks[1]["created_at_millis"], 120);
    assert_eq!(checks[1]["invalidated"], false);
    assert_eq!(
        checks[1]["labels"],
        json!([{"name": "commit", "value": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
               {"name": "assignment", "value": "asg-2"}])
    );
    assert_eq!(checks[0]["invalidated"], true);
    let (_, none, _) = forge(&["record", "check", "list", "10"]);
    assert_eq!(none, json!([]));

    // Migrated notes cannot be deleted; a migrated Resolved Finding cannot be reopened.
    let (ok, _, error) = forge(&["record", "check", "delete", "1"]);
    assert!(!ok && error.contains("migrated-note"), "{error}");
    let (ok, _, error) = forge(&["record", "finding", "reopen", "2", "--message", "Again"]);
    assert!(!ok && error.contains("migrated-note"), "{error}");
    let (ok, resolved, error) = forge(&["record", "finding", "resolve", "1", "--message", "Done"]);
    assert!(ok, "{error}");
    assert_eq!(resolved["state"], "resolved");

    let (_, findings, _) = forge(&["record", "finding", "list", "2"]);
    assert_eq!(ids(&findings), [5, 3, 2, 1]);
    let states: Vec<_> = findings
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["state"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(states, ["open", "resolved", "resolved", "resolved"]);

    // New Checks are numbered after the highest Assessment, and never reuse a deleted one.
    let (_, added, _) = forge(&[
        "record",
        "check",
        "add",
        "2",
        "--name",
        "implementation",
        "--verdict",
        "pass",
        "--message",
        "Redone",
    ]);
    assert_eq!(added["id"], 3);
    let (_, shown, _) = forge(&["record", "show", "2"]);
    assert_eq!(shown["checks"][0]["verdict"], "pass");
    forge(&["record", "check", "delete", "3"]);
    let (_, shown, _) = forge(&["record", "show", "2"]);
    assert_eq!(shown["checks"][0]["verdict"], Value::Null);
    let (_, added, _) = forge(&[
        "record",
        "check",
        "add",
        "2",
        "--name",
        "Review",
        "--verdict",
        "pass",
        "--message",
        "Ok",
    ]);
    assert_eq!(added["id"], 4);
    daemon.stop().await;
}
