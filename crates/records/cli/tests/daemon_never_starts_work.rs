//! A running daemon starts no work unless a command asks, and has no way to start an Agent.
#[path = "support/daemon.rs"]
mod daemon;

use daemon::RunningDaemon;
use forge_records_app::{Project, ProjectRepository, WorkspaceRepository};
use forge_records_store::SqliteProjectRepository;
use jsonrpsee::core::client::ClientT;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

/// The removed loop ran its first pass as the daemon started, so this is ample to see it act.
const OLD_LOOP_WOULD_HAVE_ACTED: Duration = Duration::from_secs(3);

fn git(directory: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// A Workspace with one Project whose Setup Hook leaves a marker when it runs.
struct World {
    root: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        let project = workspace.join("api");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q"]);
        git(&project, &["config", "user.email", "test@example.test"]);
        git(&project, &["config", "user.name", "Test"]);
        git(&project, &["commit", "--allow-empty", "-qm", "base"]);
        let world = Self { root };
        let store = world.store();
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
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn store(&self) -> SqliteProjectRepository {
        SqliteProjectRepository::open(&self.path("store.sqlite")).unwrap()
    }

    fn hook_marker(&self) -> PathBuf {
        self.path("hook-ran")
    }

    fn worktree_root(&self) -> PathBuf {
        self.path("workspace").join(".forge")
    }

    async fn daemon(&self) -> Running {
        Running(RunningDaemon::start(&self.path("store.sqlite"), self.root.path()).await)
    }
}

struct Running(RunningDaemon);

impl Running {
    async fn stop(self) {
        self.0.stop().await;
    }

    fn rpc_url(&self) -> String {
        self.0.rpc_url()
    }

    async fn forge(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_forge"));
        command
            .args(args)
            .args(["--server-url", &self.rpc_url(), "--json"]);
        tokio::task::spawn_blocking(move || command.output().unwrap())
            .await
            .unwrap()
    }

    async fn json(&self, args: &[&str]) -> Value {
        let output = self.forge(args).await;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    async fn open_task(&self, body: &str) -> String {
        let opened = self
            .json(&["task", "open", "--body", body, "--project", "test/api"])
            .await;
        opened["id"].as_u64().unwrap().to_string()
    }

    /// What a client can see of a Record's state: its fields and its Update Log.
    async fn observed(&self, record: &str) -> (Value, Value) {
        (
            self.json(&["record", "show", record, "--workspace", "test"])
                .await,
            self.json(&["record", "updates", record, "--workspace", "test"])
                .await,
        )
    }

    /// Calls a method with one empty object and returns the error code it fails with.
    async fn rpc_error_code(&self, method: &str) -> i32 {
        let client = jsonrpsee::http_client::HttpClientBuilder::default()
            .build(self.rpc_url())
            .unwrap();
        let error = client
            .request::<Value, _>(method, jsonrpsee::rpc_params![json!({})])
            .await
            .unwrap_err();
        let jsonrpsee::core::client::Error::Call(error) = error else {
            panic!("{method}: {error}");
        };
        error.code()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restarted_daemon_with_eligible_records_starts_nothing() {
    let world = World::new();
    let daemon = world.daemon().await;
    let marker = world.hook_marker();
    daemon
        .json(&[
            "project",
            "setup-hook",
            "set",
            "--project",
            "test/api",
            &format!("touch '{}'", marker.display()),
        ])
        .await;
    let first = daemon.open_task("First").await;
    let second = daemon.open_task("Second").await;
    let eligible = [first, second];
    let ready = daemon.json(&["ready", "--workspace", "test"]).await;
    for record in &eligible {
        assert!(
            ready.to_string().contains(&format!("\"id\":{record}")),
            "{ready}"
        );
    }
    let mut before = Vec::new();
    for record in &eligible {
        before.push(daemon.observed(record).await);
    }
    daemon.stop().await;

    let daemon = world.daemon().await;
    let deadline = Instant::now() + OLD_LOOP_WOULD_HAVE_ACTED;
    while Instant::now() < deadline {
        for (record, before) in eligible.iter().zip(&before) {
            assert_eq!(&daemon.observed(record).await, before);
        }
        let claims = daemon
            .json(&["worktree", "list", "--workspace", "test"])
            .await;
        assert_eq!(claims, json!({"worktrees": []}));
        assert!(!world.worktree_root().exists());
        assert!(!marker.exists());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dispatch_profiles_and_unstick_are_gone_from_the_cli_and_the_rpc() {
    let world = World::new();
    let daemon = world.daemon().await;

    for (command, unrecognized) in [
        (&["dispatcher", "dispatch", "1"][..], "dispatcher"),
        (&["dispatcher", "status"][..], "dispatcher"),
        (
            &["dispatcher", "task-check-acceptance", "1"][..],
            "dispatcher",
        ),
        (&["dispatcher", "task-reopen", "1"][..], "dispatcher"),
        (&["dispatcher", "reconcile"][..], "dispatcher"),
        (
            &["agent-profile", "preview", "profile.md"][..],
            "agent-profile",
        ),
        (&["task", "unstick", "1"][..], "unstick"),
    ] {
        let output = daemon.forge(command).await;
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains(&format!("unrecognized subcommand '{unrecognized}'")),
            "{command:?}: {output:?}"
        );
    }

    for method in [
        "agentDispatch_configGet",
        "agentDispatch_configSet",
        "agentDispatch_configUnset",
        "agentDispatch_profile",
        "agentDispatch_status",
        "agentDispatch_taskCheckAcceptance",
        "agentDispatch_dispatchRecord",
        "agentDispatch_assignmentAcknowledge",
        "agentDispatch_taskStart",
        "agentDispatch_assignmentTaskStart",
        "agentDispatch_assignmentInstructions",
        "agentDispatch_assignmentBootstrapFailure",
        "agentDispatch_taskReopen",
        "agentDispatch_resume",
        "agentDispatch_resetRemediation",
        "agentDispatch_assignmentInfo",
        "agentDispatch_assignmentRetire",
        "agentDispatch_assignmentResolveUnknown",
        "agentDispatch_unstickPlan",
        "agentDispatch_unstick",
        "agentDispatch_reconcile",
        "agent_profile_preview",
        "agent_profile_register",
        "record_recoverRetainedWork",
    ] {
        assert_eq!(
            daemon.rpc_error_code(method).await,
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn agent_assignment_commands_are_gone_from_the_cli_and_the_rpc() {
    let world = World::new();
    let daemon = world.daemon().await;

    for command in [
        &["assignment", "bootstrap"][..],
        &["assignment", "context"][..],
        &["assignment", "record"][..],
        &["assignment", "start"][..],
        &["assignment", "done", "--resolution", "done"][..],
        &["assignment", "comment", "note"][..],
        &["assignment", "comments"][..],
        &["assignment", "history"][..],
        &["assignment", "stack"][..],
        &["assignment", "check", "list"][..],
        &["assignment", "finding", "list"][..],
        &["assignment", "outcome"][..],
        &["assignment", "request-review"][..],
    ] {
        let output = daemon.forge(command).await;
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("unrecognized subcommand 'assignment'"),
            "{command:?}: {output:?}"
        );
    }

    for method in [
        "assignment_stack",
        "assignment_outcomeSubmit",
        "assignment_reviewRequest",
        "assignment_findingList",
        "assignment_findingShow",
        "assignment_findingRaise",
        "assignment_findingMutate",
        "assignment_checkList",
        "assignment_checkShow",
        "assignment_checkAssess",
        "assignment_checkInvalidate",
        "assignment_bootstrap",
        "assignment_context",
        "assignment_record",
        "assignment_comments",
        "assignment_history",
        "assignment_comment",
        "assignment_start",
        "assignment_done",
    ] {
        assert_eq!(
            daemon.rpc_error_code(method).await,
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    daemon.stop().await;
}
