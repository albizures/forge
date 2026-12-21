//! The lifecycle through the real daemon and CLI: only prerequisites and an Open parent
//! Spec refuse `start`, only unfinished children refuse `done`, and `reopen` returns work
//! to Open.
use crate::support::Board;
use serde_json::{Value, json};

#[test]
fn start_is_refused_only_for_a_started_record_an_unfinished_prerequisite_or_an_open_parent_spec() {
    let world = Board::new();

    let started = world.task("Already started");
    world.start(&started);
    let refused = world.refused(&["record", "start", &started]);
    assert!(refused.contains("invalid-status-transition"), "{refused}");

    let prerequisite = world.task("Prerequisite");
    let waiting = world.task("Waits");
    world.relate(&waiting, &prerequisite);
    let refused = world.refused(&["record", "start", &waiting]);
    assert!(refused.contains("dependencies-not-done"), "{refused}");
    world.start(&prerequisite);
    let refused = world.refused(&["record", "start", &waiting]);
    assert!(refused.contains("dependencies-not-done"), "{refused}");
    world.done(&prerequisite);
    world.start(&waiting);

    let spec = world.spec("Draft plan");
    let planned = world.under_spec(&spec, "Planned");
    let refused = world.refused(&["record", "start", &planned]);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): the word is
    // `parent-draft-open`, and the message names the Draft parent by its type.
    assert!(
        refused.contains(&format!(
            "parent-draft-open: spec {spec} is a Draft type and still Open"
        )),
        "{refused}"
    );
    world.start(&spec);
    world.start(&planned);

    // There is no override, no Execution Mode and no owner to change first.
    let output = world.forge(&["record", "start", &started, "--force"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop();
}

#[test]
#[allow(clippy::too_many_lines)] // One story through the real CLI.
fn done_needs_a_resolution_from_open_and_is_refused_only_by_unfinished_children() {
    let world = Board::new();

    let task = world.task("Finished elsewhere");
    let refused = world.refused(&["record", "done", &task]);
    assert!(refused.contains("resolution-required"), "{refused}");
    let refused = world.refused(&["record", "done", &task, "--message", "  "]);
    assert!(refused.contains("invalid-resolution"), "{refused}");
    assert_eq!(world.status(&task), "open");
    let done = world.json(&["record", "done", &task, "--message", "Shipped in #12"]);
    assert_eq!(done["status"], "done");
    assert_eq!(done["completion_resolution"], "Shipped in #12");

    // From In Progress the resolution is optional; prerequisites, a failing Check and an
    // open Finding are never read.
    let prerequisite = world.task("Unfinished prerequisite");
    let worked = world.task("Worked");
    world.relate(&worked, &prerequisite);
    world.json(&["record", "done", &prerequisite, "--message", "For now"]);
    world.start(&worked);
    world.json(&["record", "reopen", &prerequisite, "--message", "Not yet"]);
    world.json(&[
        "record",
        "finding",
        "raise",
        &worked,
        "--author",
        "reviewer",
        "--message",
        "Broken",
    ]);
    world.json(&[
        "record",
        "check",
        "add",
        &worked,
        "--name",
        "Review",
        "--verdict",
        "fail",
        "--message",
        "Not yet",
    ]);
    let done = world.json(&["record", "done", &worked]);
    assert_eq!(done["status"], "done");
    assert_eq!(done["completion_resolution"], Value::Null);

    // Every Record Type completes from Open with a resolution; children first.
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`, and a child with `--under`.
    let wayfinder = world.open(&[
        "record",
        "open",
        "--type",
        "wayfinder",
        "--body",
        "Map",
        "--project",
        "api",
    ]);
    let grilling = world.open(&[
        "record", "open", "--type", "grilling", "--body", "Decide", "--under", &wayfinder,
    ]);
    for opened in [
        world.generic("Generic"),
        world.spec("Spec"),
        grilling,
        wayfinder,
        world.open(&[
            "record",
            "open",
            "--type",
            "initiative",
            "--body",
            "Initiative",
            "--no-projects",
        ]),
    ] {
        let done = world.json(&["record", "done", &opened, "--message", "Not needed"]);
        assert_eq!(done["status"], "done", "{done}");
    }

    let spec = world.spec("Plan");
    let child = world.under_spec(&spec, "Child");
    world.start(&spec);
    let refused = world.refused(&["record", "done", &spec, "--message", "x"]);
    assert!(refused.contains("children-not-done"), "{refused}");
    world.json(&["record", "done", &child, "--message", "Skipped"]);
    world.done(&spec);

    let output = world.forge(&["record", "done", &task, "--force", "--message", "x"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop();
}

#[test]
fn reopen_returns_work_to_open_and_keeps_the_old_resolution_in_its_update() {
    let world = Board::new();

    let started = world.task("Blocked mid-work");
    world.start(&started);
    let output = world.forge(&["record", "reopen", &started]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let refused = world.refused(&["record", "reopen", &started, "--message", " "]);
    assert!(refused.contains("invalid-message"), "{refused}");
    let reopened = world.json(&["record", "reopen", &started, "--message", "Blocked on #3"]);
    assert_eq!(reopened["status"], "open");
    let update = &world.updates(&started)[0];
    assert_eq!(update["kind"], "reopened", "{update}");
    assert_eq!(update["from_status"], "in_progress");
    assert_eq!(update["to_status"], "open");
    assert_eq!(update["message"], "Blocked on #3");
    assert_eq!(update["previous_resolution"], Value::Null);

    // A Done Record keeps its old resolution only in the Update; started dependents stay.
    let done = world.task("Completed by mistake");
    let dependent = world.task("Dependent");
    world.relate(&dependent, &done);
    world.json(&["record", "done", &done, "--message", "Merged"]);
    world.start(&dependent);
    let reopened = world.json(&["record", "reopen", &done, "--message", "Reverted"]);
    assert_eq!(reopened["status"], "open");
    assert_eq!(reopened["completion_resolution"], Value::Null);
    let update = &world.updates(&done)[0];
    assert_eq!(update["kind"], "reopened", "{update}");
    assert_eq!(update["from_status"], "done");
    assert_eq!(update["message"], "Reverted");
    assert_eq!(update["previous_resolution"], "Merged");
    assert_eq!(world.status(&dependent), "in_progress");
    let output = world.forge(&["record", "updates", &done]);
    let human = world.human(&["record", "updates", &done]);
    assert!(output.status.success());
    let human = String::from_utf8_lossy(&human.stdout);
    assert!(
        human.contains("Reverted") && human.contains("Merged"),
        "{human}"
    );

    let refused = world.refused(&["record", "reopen", &world.task("Open"), "--message", "x"]);
    assert!(refused.contains("invalid-status-transition"), "{refused}");

    // A Done Record under a Done parent stays Done.
    let spec = world.spec("Finished plan");
    let child = world.under_spec(&spec, "Finished child");
    world.start(&spec);
    world.json(&["record", "done", &child, "--message", "Done"]);
    world.done(&spec);
    let refused = world.refused(&["record", "reopen", &child, "--message", "Again"]);
    assert!(refused.contains("parent-done"), "{refused}");
    assert_eq!(world.status(&child), "done");

    // An In Progress child of a Done parent can be put down.
    // Changed by "What are the relationship behaviours?" (issue 05): a Done Record never gains a
    // child, so the parent is made Done behind the daemon's back, as a legacy Board may hold.
    let parent = world.generic("Finished parent");
    let child = world.generic("Late child");
    world.start(&child);
    world.json(&[
        "record", "relate", &child, "--kind", "child-of", "--to", &parent,
    ]);
    let connection = rusqlite::Connection::open(world.world.database()).unwrap();
    connection
        .busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    connection
        .execute(
            "UPDATE records SET status = 'done', completion_resolution = 'Done' WHERE id = ?1",
            [parent.parse::<i64>().unwrap()],
        )
        .unwrap();
    let reopened = world.json(&["record", "reopen", &child, "--message", "Put down"]);
    assert_eq!(reopened["status"], "open");
    world.stop();
}

#[test]
fn tasks_join_an_open_or_started_spec_but_not_a_done_one_and_spec_start_validates_nothing() {
    let world = Board::new();
    let spec = world.spec("Plan");
    let first = world.under_spec(&spec, "First");
    // A Generic child would once have made the plan invalid at start.
    let note = world.open(&[
        "record",
        "open",
        "--type",
        "generic",
        "--body",
        "Note",
        "--project",
        "api",
    ]);
    world.json(&[
        "record", "relate", &note, "--kind", "child-of", "--to", &first,
    ]);
    world.start(&spec);
    let second = world.under_spec(&spec, "Second");
    world.start(&second);
    for record in [&note, &second, &first] {
        world.json(&["record", "done", record, "--message", "Done"]);
    }
    world.done(&spec);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): a child opens with `--under`,
    // and `spec-done` is `parent-done`.
    let refused = world.refused(&[
        "record", "open", "--type", "task", "--under", &spec, "--body", "Late",
    ]);
    assert!(refused.contains("parent-done"), "{refused}");
    world.stop();
}

#[test]
fn a_body_edit_logs_only_body_edited() {
    let world = Board::new();
    let task = world.task("First draft");
    world.start(&task);
    let before = world.show(&task);
    let updates = world.updates(&task).len();

    let edited = world.json(&["record", "edit", &task, "--body", "Second draft"]);
    let mut expected = before.clone();
    expected["body"] = json!("Second draft");
    assert_eq!(world.show(&task), expected);
    assert_eq!(edited["body"], "Second draft");
    let after = world.updates(&task);
    assert_eq!(after.len(), updates + 1);
    assert_eq!(after[0]["kind"], "body-edited");

    world.json(&["record", "done", &task, "--message", "Done"]);
    let refused = world.refused(&["record", "edit", &task, "--body", "Too late"]);
    assert!(refused.contains("invalid-status-transition"), "{refused}");
    world.json(&["record", "reopen", &task, "--message", "More to do"]);
    let edited = world.json(&["record", "edit", &task, "--body", "Third draft"]);
    assert_eq!(edited["body"], "Third draft");
    world.stop();
}

#[test]
fn a_body_edit_reads_a_dash_from_standard_input() {
    let world = Board::new();
    let task = world.task("First draft");
    let edit = ["record", "edit", &task, "--body", "-"];
    let body = "# Second draft\n\nWith `code` and $HOME\n";
    world.caller().run_with_input(&edit, body).ok();
    assert_eq!(world.show(&task)["body"], body);
    world.stop();
}

#[test]
fn force_and_execution_mode_are_gone_from_the_cli_and_the_rpc() {
    let world = Board::new();
    let task = world.task("Task");
    for command in [
        &["record", "execution-mode", &task, "--mode", "manual"][..],
        &["record", "done", &task, "--force", "--message", "x"][..],
    ] {
        let output = world.forge(command);
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
    }
    let error = world.rpc("record_executionModeSet", json!({}));
    let jsonrpsee::core::client::Error::Call(error) = error else {
        panic!("{error}");
    };
    assert_eq!(error.code(), jsonrpsee::types::error::METHOD_NOT_FOUND_CODE);
    let id: u64 = task.parse().unwrap();
    let error = world.rpc(
        "record_done",
        json!({"id": id, "completion_resolution": "x", "force": true}),
    );
    let jsonrpsee::core::client::Error::Call(error) = error else {
        panic!("{error}");
    };
    assert_eq!(
        error.code(),
        jsonrpsee::types::error::INVALID_PARAMS_CODE,
        "{error}"
    );
    assert_eq!(world.status(&task), "open");
    world.stop();
}
