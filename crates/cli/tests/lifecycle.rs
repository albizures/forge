//! The lifecycle through the real daemon and CLI: only prerequisites and an Open parent
//! Spec refuse `start`, only unfinished children refuse `done`, and `reopen` returns work
//! to Open.
#[path = "support/daemon.rs"]
mod daemon;

use daemon::RunningDaemon;
use forge_app::{Project, ProjectRepository, WorkspaceRepository};
use forge_store::SqliteProjectRepository;
use jsonrpsee::core::client::ClientT;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn git(directory: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// A Workspace `test` with one Project `test/api`, served by a real daemon.
struct World {
    root: tempfile::TempDir,
    daemon: RunningDaemon,
}

impl World {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        let project = workspace.join("api");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q"]);
        git(&project, &["config", "user.email", "test@example.test"]);
        git(&project, &["config", "user.name", "Test"]);
        git(&project, &["commit", "--allow-empty", "-qm", "base"]);
        let store = SqliteProjectRepository::open(&root.path().join("store.sqlite")).unwrap();
        store.create_workspace("test", "test", &workspace).unwrap();
        store
            .register(&Project {
                reference: "test/api".into(),
                workspace_id: "test".into(),
                slug: "api".into(),
                project_root: project.canonicalize().unwrap(),
                origin_url: "https://example.test/api".into(),
            })
            .unwrap();
        drop(store);
        let daemon = RunningDaemon::start(&root.path().join("store.sqlite"), root.path()).await;
        Self { root, daemon }
    }

    fn project_root(&self) -> PathBuf {
        self.root.path().join("workspace").join("api")
    }

    async fn forge(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_forge"));
        command.args(args).args([
            "--workspace",
            "test",
            "--server-url",
            &self.daemon.rpc_url(),
            "--json",
        ]);
        tokio::task::spawn_blocking(move || command.output().unwrap())
            .await
            .unwrap()
    }

    async fn json(&self, args: &[&str]) -> Value {
        let output = self.forge(args).await;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// Runs a command that must fail and returns what it printed on stderr.
    async fn refused(&self, args: &[&str]) -> String {
        let output = self.forge(args).await;
        assert!(!output.status.success(), "{args:?} succeeded: {output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    async fn open(&self, args: &[&str]) -> String {
        self.json(args).await["id"].as_u64().unwrap().to_string()
    }

    async fn task(&self, body: &str) -> String {
        self.open(&["task", "open", "--body", body, "--project", "test/api"])
            .await
    }

    async fn spec(&self, body: &str) -> String {
        self.open(&["spec", "open", "--body", body, "--project", "test/api"])
            .await
    }

    async fn under_spec(&self, spec: &str, body: &str) -> String {
        self.open(&["task", "under-spec", "--spec", spec, "--body", body])
            .await
    }

    async fn generic(&self, body: &str) -> String {
        self.open(&["record", "open", "--body", body, "--no-projects"])
            .await
    }

    async fn show(&self, record: &str) -> Value {
        self.json(&["record", "show", record]).await
    }

    async fn status(&self, record: &str) -> String {
        self.show(record).await["status"].as_str().unwrap().into()
    }

    async fn updates(&self, record: &str) -> Vec<Value> {
        self.json(&["record", "updates", record]).await["updates"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn start(&self, record: &str) {
        self.json(&["record", "start", record]).await;
    }

    async fn done(&self, record: &str) {
        self.json(&["record", "done", record]).await;
    }

    async fn rpc(&self, method: &str, params: Value) -> jsonrpsee::core::client::Error {
        let client = jsonrpsee::http_client::HttpClientBuilder::default()
            .build(self.daemon.rpc_url())
            .unwrap();
        client
            .request::<Value, _>(method, jsonrpsee::rpc_params![params])
            .await
            .unwrap_err()
    }

    async fn stop(self) {
        self.daemon.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_is_refused_only_for_a_started_record_an_unfinished_prerequisite_or_an_open_parent_spec()
 {
    let world = World::new().await;

    let started = world.task("Already started").await;
    world.start(&started).await;
    let refused = world.refused(&["record", "start", &started]).await;
    assert!(refused.contains("invalid-status-transition"), "{refused}");

    let prerequisite = world.task("Prerequisite").await;
    let waiting = world.task("Waits").await;
    world
        .json(&[
            "record",
            "relate",
            &waiting,
            "--kind",
            "waits-for",
            "--to",
            &prerequisite,
        ])
        .await;
    let refused = world.refused(&["record", "start", &waiting]).await;
    assert!(refused.contains("dependencies-not-done"), "{refused}");
    world.start(&prerequisite).await;
    let refused = world.refused(&["record", "start", &waiting]).await;
    assert!(refused.contains("dependencies-not-done"), "{refused}");
    world.done(&prerequisite).await;
    world.start(&waiting).await;

    let spec = world.spec("Draft plan").await;
    let planned = world.under_spec(&spec, "Planned").await;
    let refused = world.refused(&["record", "start", &planned]).await;
    assert!(refused.contains("parent-spec-open"), "{refused}");
    world.start(&spec).await;
    world.start(&planned).await;

    // There is no override, no Execution Mode and no owner to change first.
    let output = world.forge(&["record", "start", &started, "--force"]).await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn done_needs_a_resolution_from_open_and_is_refused_only_by_unfinished_children() {
    let world = World::new().await;

    let task = world.task("Finished elsewhere").await;
    let refused = world.refused(&["record", "done", &task]).await;
    assert!(refused.contains("resolution-required"), "{refused}");
    let refused = world
        .refused(&["record", "done", &task, "--message", "  "])
        .await;
    assert!(refused.contains("invalid-resolution"), "{refused}");
    assert_eq!(world.status(&task).await, "open");
    let done = world
        .json(&["record", "done", &task, "--message", "Shipped in #12"])
        .await;
    assert_eq!(done["status"], "done");
    assert_eq!(done["completion_resolution"], "Shipped in #12");

    // From In Progress the resolution is optional; prerequisites, pending Checks and a
    // blocking Finding are never read.
    let prerequisite = world.task("Unfinished prerequisite").await;
    let worked = world.task("Worked").await;
    world.start(&worked).await;
    world
        .json(&[
            "record",
            "relate",
            &worked,
            "--kind",
            "waits-for",
            "--to",
            &prerequisite,
        ])
        .await;
    world
        .json(&[
            "record",
            "finding",
            "raise",
            &worked,
            "--severity",
            "critical",
            "--actor",
            "reviewer",
            "--message",
            "Broken",
        ])
        .await;
    let done = world.json(&["record", "done", &worked]).await;
    assert_eq!(done["status"], "done");
    assert_eq!(done["completion_resolution"], Value::Null);

    // Every Record Type completes from Open with a resolution; children first.
    let wayfinder = world
        .open(&[
            "wayfinder",
            "open",
            "--body",
            "Map",
            "--project",
            "test/api",
        ])
        .await;
    let grilling = world
        .open(&[
            "grilling",
            "open",
            "--body",
            "Decide",
            "--wayfinder",
            &wayfinder,
        ])
        .await;
    for opened in [
        world.generic("Generic").await,
        world.spec("Spec").await,
        grilling,
        wayfinder,
        world
            .open(&["initiative", "open", "--body", "Initiative"])
            .await,
    ] {
        let done = world
            .json(&["record", "done", &opened, "--message", "Not needed"])
            .await;
        assert_eq!(done["status"], "done", "{done}");
    }

    let spec = world.spec("Plan").await;
    let child = world.under_spec(&spec, "Child").await;
    world.start(&spec).await;
    let refused = world
        .refused(&["record", "done", &spec, "--message", "x"])
        .await;
    assert!(refused.contains("children-not-done"), "{refused}");
    world
        .json(&["record", "done", &child, "--message", "Skipped"])
        .await;
    world.done(&spec).await;

    let output = world
        .forge(&["record", "done", &task, "--force", "--message", "x"])
        .await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reopen_returns_work_to_open_and_keeps_the_old_resolution_in_its_update() {
    let world = World::new().await;

    let started = world.task("Blocked mid-work").await;
    world.start(&started).await;
    let output = world.forge(&["record", "reopen", &started]).await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let refused = world
        .refused(&["record", "reopen", &started, "--message", " "])
        .await;
    assert!(refused.contains("invalid-message"), "{refused}");
    let reopened = world
        .json(&["record", "reopen", &started, "--message", "Blocked on #3"])
        .await;
    assert_eq!(reopened["status"], "open");
    let update = &world.updates(&started).await[0];
    assert_eq!(update["kind"], "reopened", "{update}");
    assert_eq!(update["from_status"], "in_progress");
    assert_eq!(update["to_status"], "open");
    assert_eq!(update["message"], "Blocked on #3");
    assert_eq!(update["previous_resolution"], Value::Null);

    // A Done Record keeps its old resolution only in the Update; started dependents stay.
    let done = world.task("Completed by mistake").await;
    let dependent = world.task("Dependent").await;
    world
        .json(&[
            "record",
            "relate",
            &dependent,
            "--kind",
            "waits-for",
            "--to",
            &done,
        ])
        .await;
    world
        .json(&["record", "done", &done, "--message", "Merged"])
        .await;
    world.start(&dependent).await;
    let reopened = world
        .json(&["record", "reopen", &done, "--message", "Reverted"])
        .await;
    assert_eq!(reopened["status"], "open");
    assert_eq!(reopened["completion_resolution"], Value::Null);
    let update = &world.updates(&done).await[0];
    assert_eq!(update["kind"], "reopened", "{update}");
    assert_eq!(update["from_status"], "done");
    assert_eq!(update["message"], "Reverted");
    assert_eq!(update["previous_resolution"], "Merged");
    assert_eq!(world.status(&dependent).await, "in_progress");
    let output = world.forge(&["record", "updates", &done]).await;
    let human = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "updates", &done, "--workspace", "test"])
        .args(["--server-url", &world.daemon.rpc_url()])
        .output()
        .unwrap();
    assert!(output.status.success());
    let human = String::from_utf8_lossy(&human.stdout);
    assert!(
        human.contains("Reverted") && human.contains("Merged"),
        "{human}"
    );

    let refused = world
        .refused(&[
            "record",
            "reopen",
            &world.task("Open").await,
            "--message",
            "x",
        ])
        .await;
    assert!(refused.contains("invalid-status-transition"), "{refused}");

    // A Done Record under a Done parent stays Done.
    let spec = world.spec("Finished plan").await;
    let child = world.under_spec(&spec, "Finished child").await;
    world.start(&spec).await;
    world
        .json(&["record", "done", &child, "--message", "Done"])
        .await;
    world.done(&spec).await;
    let refused = world
        .refused(&["record", "reopen", &child, "--message", "Again"])
        .await;
    assert!(refused.contains("parent-done"), "{refused}");
    assert_eq!(world.status(&child).await, "done");

    // An In Progress child of a Done parent can be put down.
    let parent = world.generic("Finished parent").await;
    world
        .json(&["record", "done", &parent, "--message", "Done"])
        .await;
    let child = world.generic("Late child").await;
    world.start(&child).await;
    world
        .json(&[
            "record", "relate", &child, "--kind", "child-of", "--to", &parent,
        ])
        .await;
    let reopened = world
        .json(&["record", "reopen", &child, "--message", "Put down"])
        .await;
    assert_eq!(reopened["status"], "open");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tasks_join_an_open_or_started_spec_but_not_a_done_one_and_spec_start_validates_nothing() {
    let world = World::new().await;
    let spec = world.spec("Plan").await;
    let first = world.under_spec(&spec, "First").await;
    // A Generic child would once have made the plan invalid at start.
    let note = world
        .open(&["record", "open", "--body", "Note", "--project", "test/api"])
        .await;
    world
        .json(&[
            "record", "relate", &note, "--kind", "child-of", "--to", &first,
        ])
        .await;
    world.start(&spec).await;
    let second = world.under_spec(&spec, "Second").await;
    world.start(&second).await;
    for record in [&note, &second, &first] {
        world
            .json(&["record", "done", record, "--message", "Done"])
            .await;
    }
    world.done(&spec).await;
    let refused = world
        .refused(&["task", "under-spec", "--spec", &spec, "--body", "Late"])
        .await;
    assert!(refused.contains("spec-done"), "{refused}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_body_edit_logs_only_body_edited_and_opening_a_task_reads_no_git() {
    let world = World::new().await;
    // Opening a Task no longer resolves the Project's HEAD.
    std::fs::remove_dir_all(world.project_root().join(".git")).unwrap();
    let task = world.task("First draft").await;
    world.start(&task).await;
    let before = world.show(&task).await;
    let updates = world.updates(&task).await.len();

    let edited = world
        .json(&["record", "edit", &task, "--body", "Second draft"])
        .await;
    let mut expected = before.clone();
    expected["body"] = json!("Second draft");
    assert_eq!(world.show(&task).await, expected);
    assert_eq!(edited["body"], "Second draft");
    let after = world.updates(&task).await;
    assert_eq!(after.len(), updates + 1);
    assert_eq!(after[0]["kind"], "body-edited");

    world
        .json(&["record", "done", &task, "--message", "Done"])
        .await;
    let refused = world
        .refused(&["record", "edit", &task, "--body", "Too late"])
        .await;
    assert!(refused.contains("invalid-status-transition"), "{refused}");
    world
        .json(&["record", "reopen", &task, "--message", "More to do"])
        .await;
    let edited = world
        .json(&["record", "edit", &task, "--body", "Third draft"])
        .await;
    assert_eq!(edited["body"], "Third draft");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn force_and_execution_mode_are_gone_from_the_cli_and_the_rpc() {
    let world = World::new().await;
    let task = world.task("Task").await;
    for command in [
        &["record", "execution-mode", &task, "--mode", "manual"][..],
        &["record", "done", &task, "--force", "--message", "x"][..],
    ] {
        let output = world.forge(command).await;
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
    }
    let error = world.rpc("record_executionModeSet", json!({})).await;
    let jsonrpsee::core::client::Error::Call(error) = error else {
        panic!("{error}");
    };
    assert_eq!(error.code(), jsonrpsee::types::error::METHOD_NOT_FOUND_CODE);
    let id: u64 = task.parse().unwrap();
    let error = world
        .rpc(
            "record_done",
            json!({"workspace": "test", "id": id, "completion_resolution": "x", "force": true}),
        )
        .await;
    let jsonrpsee::core::client::Error::Call(error) = error else {
        panic!("{error}");
    };
    assert_eq!(
        error.code(),
        jsonrpsee::types::error::INVALID_PARAMS_CODE,
        "{error}"
    );
    assert_eq!(world.status(&task).await, "open");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn past_forced_completions_still_show_after_the_upgrade() {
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
    forge_store::upgrade::migrate(&store).unwrap();
    let daemon = RunningDaemon::start(&store, root.path()).await;

    let output = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "show", "3", "--workspace", "main", "--json"])
        .args(["--server-url", &daemon.rpc_url()])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(shown["status"], "done");
    assert_eq!(shown["forced_completion"]["update_id"], 11);
    assert_eq!(shown["forced_completion"]["actor"], "operator");
    assert_eq!(shown["forced_completion"]["resolution"], "Shipped by hand");
    let human = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["record", "show", "3", "--workspace", "main"])
        .args(["--server-url", &daemon.rpc_url()])
        .output()
        .unwrap();
    let human = String::from_utf8_lossy(&human.stdout);
    assert!(
        human.contains("Forced completion by operator (update 11): Shipped by hand"),
        "{human}"
    );
    daemon.stop().await;
}
