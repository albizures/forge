use forge_app::{
    AgentDispatchRepository, Application, ManagedWorktreeRepository, NewTypedRecord, Project,
    ProjectRepository, RecordRepository, RecordType, WorkspaceDispatchRepository,
    WorkspaceRepository,
    agent_profiles::ResourceCatalog,
    check_templates::{CheckCriterion, TemplateReplacement},
};
use forge_server::{Daemon, DaemonConfig, GitInspector, router, serve};
use forge_store::SqliteProjectRepository;
use jsonrpsee::core::client::ClientT;
use serde_json::{Value, json};
use std::process::{Command, Output};

#[path = "support/manual_cli.rs"]
mod manual_cli;

/// The real daemon over a throwaway store, driven by the delivered CLI. Its tests observe the
/// mode a new Task gets, so they never set a stored mode.
struct Served {
    root: tempfile::TempDir,
    database: std::path::PathBuf,
    endpoint: String,
    daemon: tokio::task::JoinHandle<Result<(), std::io::Error>>,
}
impl Served {
    async fn new(seed: impl FnOnce(&SqliteProjectRepository, &std::path::Path)) -> Self {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().canonicalize().unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.test"],
            &["config", "user.name", "Test"],
            &["commit", "--allow-empty", "-qm", "base"],
        ] {
            assert!(
                Command::new("git")
                    .current_dir(&workspace)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let database = workspace.join("forge.sqlite");
        let store = SqliteProjectRepository::open(&database).unwrap();
        store.create_workspace("test", "Test", &workspace).unwrap();
        store
            .register(&Project {
                reference: "test/api".into(),
                workspace_id: "test".into(),
                slug: "api".into(),
                project_root: workspace.clone(),
                origin_url: "https://example.test/api.git".into(),
            })
            .unwrap();
        seed(&store, &workspace);
        drop(store);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let bind_addr = listener.local_addr().unwrap();
        drop(listener);
        let daemon = tokio::spawn(serve(DaemonConfig {
            bind_addr,
            store_path: database.clone(),
            managed: None,
        }));
        for _ in 0..100 {
            if tokio::net::TcpStream::connect(bind_addr).await.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        Self {
            root,
            database,
            endpoint: format!("http://{bind_addr}/rpc"),
            daemon,
        }
    }
    fn run(&self, args: &[&str]) -> Output {
        tokio::task::block_in_place(|| {
            Command::new(env!("CARGO_BIN_EXE_forge"))
                .args(args)
                .args(["--server-url", &self.endpoint])
                .current_dir(self.root.path())
                .output()
                .unwrap()
        })
    }
    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(&[args, &["--json"]].concat());
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
    fn open(&self, args: &[&str]) -> String {
        let opened = self.json(args);
        let id = opened["id"].to_string();
        if args[0] == "task" {
            for record in [opened, self.json(&["record", "show", &id])] {
                assert_eq!(record["execution_mode"], "manual", "{args:?}");
            }
        }
        id
    }
    fn select(&self, id: &str, mode: &str, expected: &str) -> Output {
        self.run(&[
            "record",
            "execution-mode",
            id,
            mode,
            "--expected",
            expected,
            "--actor",
            "human",
            "--message",
            "Explicit policy",
            "--json",
        ])
    }
}
impl Drop for Served {
    fn drop(&mut self) {
        self.daemon.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_project_tasks_are_manual_and_can_be_started_and_completed() {
    let served = Served::new(|_, _| {}).await;
    let spec = served.open(&["spec", "open", "--body", "Spec", "--project", "test/api"]);
    let wayfinder = served.open(&[
        "wayfinder",
        "open",
        "--body",
        "Map",
        "--project",
        "test/api",
    ]);
    let standalone = served.open(&["task", "open", "--body", "Alone", "--project", "test/api"]);
    let under_spec = served.open(&["task", "under-spec", "--body", "Child", "--spec", &spec]);
    let under_wayfinder = served.open(&[
        "task",
        "under-wayfinder",
        "--body",
        "Child",
        "--wayfinder",
        &wayfinder,
    ]);
    served.json(&["record", "start", &spec]);
    for id in [standalone, under_spec, under_wayfinder] {
        let started = served.json(&["record", "start", &id]);
        assert_eq!(started["status"], "in_progress");
        assert_eq!(started["execution_mode"], "manual");
        assert!(!served.run(&["record", "done", &id]).status.success());
        let checks = served.json(&["record", "check", "list", &id]);
        assert_eq!(checks.as_array().unwrap().len(), 1, "{checks}");
        manual_cli::pass(
            |args| served.run(args),
            &id,
            checks[0]["id"].as_u64().unwrap(),
            served.root.path(),
        );
        assert_eq!(served.json(&["record", "done", &id])["status"], "done");
        let updates = served.json(&["record", "updates", &id]);
        assert!(
            !updates["updates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|update| update["kind"] == "execution-mode-changed"),
            "{updates}"
        );
    }
}

/// A Stack-ready Check Template whose Checks pin one launchable Task profile.
fn pin_profiles(store: &SqliteProjectRepository, workspace: &std::path::Path) {
    let skill = workspace.join(".agents/skills/entry");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: entry\ndescription: entry\n---\nbody",
    )
    .unwrap();
    std::fs::create_dir_all(workspace.join(".agents/profiles")).unwrap();
    std::fs::write(
            workspace.join(".agents/profiles/task.md"),
            "---\nversion: 1\nruntime: herdr/pi\nmodel: openai/gpt-5\nthinkingLevel: low\ntools: [read]\nskills: [{name: entry}]\n---\nDeliver.\n",
        )
        .unwrap();
    let policy = ResourceCatalog::discover(&workspace.join("operator"), workspace)
        .unwrap()
        .resolve(workspace, ".agents/profiles/task.md")
        .unwrap();
    let profile = store
        .register_agent_profile("test", RecordType::Task, &policy)
        .unwrap();
    store
        .replace_check_template(
            "test/api",
            &TemplateReplacement {
                expected_version: 0,
                actor: "operator".into(),
                message: "Pin profiles".into(),
                criteria: ["Implementation", "Publication"]
                    .map(|name| CheckCriterion {
                        name: name.into(),
                        description: name.into(),
                        profile_revision: Some(profile.revision),
                    })
                    .into(),
            },
        )
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_a_new_task_to_dispatched_validates_its_check_profiles() {
    // The daemon's profile preflight requires an installed CLI beside its own executable.
    if std::env::var_os("FORGE_MODE_SWITCH_CHILD").is_none() {
        let install = tempfile::tempdir().unwrap();
        let child = install.path().join("forge-server");
        std::fs::copy(std::env::current_exe().unwrap(), &child).unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_forge"), install.path().join("forge"))
            .unwrap();
        let output = tokio::task::block_in_place(|| {
            Command::new(child)
                .args([
                    "--exact",
                    "switching_a_new_task_to_dispatched_validates_its_check_profiles",
                    "--nocapture",
                ])
                .env("FORGE_MODE_SWITCH_CHILD", "1")
                .output()
                .unwrap()
        });
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let served = Served::new(pin_profiles).await;
    let spec = served.open(&["spec", "open", "--body", "Spec", "--project", "test/api"]);
    let id = served.open(&[
        "task",
        "under-spec",
        "--body",
        "Guarded",
        "--spec",
        &spec,
        "--expected-template-version",
        "1",
    ]);
    let skill = served.root.path().join(".agents/skills/entry/SKILL.md");
    let contents = std::fs::read(&skill).unwrap();
    std::fs::remove_file(&skill).unwrap();
    let refused = served.select(&id, "dispatched", "manual");
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("invalid-check-profile"),
        "{refused:?}"
    );
    let stale = served.select(&id, "manual", "dispatched");
    assert!(String::from_utf8_lossy(&stale.stderr).contains("stale-execution-mode"));
    assert_eq!(
        served.json(&["record", "show", &id])["execution_mode"],
        "manual"
    );
    std::fs::write(&skill, contents).unwrap();
    let changed = served.select(&id, "dispatched", "manual");
    assert!(
        changed.status.success(),
        "{}",
        String::from_utf8_lossy(&changed.stderr)
    );
    let shown = served.json(&["record", "show", &id]);
    assert_eq!(shown["execution_mode"], "dispatched");
    assert_eq!(shown["status"], "open");
    let store = SqliteProjectRepository::open(&served.database).unwrap();
    let id: u64 = id.parse().unwrap();
    assert!(store.list_agent_assignments(id).unwrap().is_empty());
    assert!(store.worktree_claim(id).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines)]
async fn cli_explicit_mode_selection_is_scoped_recorded_and_never_implicit_in_start() {
    let root = tempfile::tempdir().unwrap();
    let database = root.path().join("forge.sqlite");
    let store = SqliteProjectRepository::open(&database).unwrap();
    store.create_workspace("test", "Test", root.path()).unwrap();
    store
        .register(&Project {
            reference: "test/api".into(),
            workspace_id: "test".into(),
            slug: "api".into(),
            project_root: root.path().canonicalize().unwrap(),
            origin_url: "https://example.test/api.git".into(),
        })
        .unwrap();
    let task = store
        .open_typed_record(&NewTypedRecord {
            record_type: RecordType::Task,
            body: "Deliver report".into(),
            project_slugs: vec!["test/api".into()],
            generated_by_ids: vec![],
        })
        .unwrap();
    let task = store
        .set_stored_execution_mode(task.id, forge_app::ExecutionMode::Dispatched)
        .unwrap();
    let id = task.id.to_string();
    let app = Application::new(
        Box::new(SqliteProjectRepository::open(&database).unwrap()),
        Box::new(GitInspector),
    )
    .with_workspace_repository(Box::new(store));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/rpc", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, router(Daemon::new(app)))
            .await
            .unwrap();
    });
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_forge"))
            .args(args)
            .args(["--server-url", &endpoint])
            .current_dir(root.path())
            .output()
            .unwrap()
    };
    let start = run(&["record", "start", &id]);
    assert!(!start.status.success());
    assert!(String::from_utf8_lossy(&start.stderr).contains("dispatched-start-forbidden"));
    assert!(String::from_utf8_lossy(&start.stderr).contains("forge record execution-mode"));
    let shown: Value =
        serde_json::from_slice(&run(&["record", "show", &id, "--json"]).stdout).unwrap();
    assert_eq!(shown["execution_mode"], "dispatched");
    assert_eq!(shown["status"], "open");
    let changed = run(&[
        "record",
        "execution-mode",
        &id,
        "manual",
        "--expected",
        "dispatched",
        "--actor",
        "human",
        "--message",
        "Manual delivery",
        "--json",
    ]);
    assert!(
        changed.status.success(),
        "{}",
        String::from_utf8_lossy(&changed.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&changed.stdout).unwrap()["execution_mode"],
        "manual"
    );
    let start = run(&["record", "start", &id]);
    assert!(
        start.status.success(),
        "{}",
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(String::from_utf8_lossy(&start.stdout).contains("manual"));
    let invalid = run(&[
        "record",
        "execution-mode",
        &id,
        "dispatched",
        "--expected",
        "manual",
        "--actor",
        "human",
        "--message",
        "Missing profile",
    ]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid-check-profile"));
    let updates: Value =
        serde_json::from_slice(&run(&["record", "updates", &id, "--json"]).stdout).unwrap();
    let update = updates["updates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["kind"] == "execution-mode-changed")
        .unwrap();
    assert_eq!(update["from_mode"], "dispatched");
    assert_eq!(update["to_mode"], "manual");
    assert_eq!(update["mode_actor"], "human");
    assert_eq!(update["mode_message"], "Manual delivery");
    let human = run(&["record", "updates", &id]);
    assert!(
        String::from_utf8_lossy(&human.stdout)
            .contains("dispatched -> manual by human: Manual delivery")
    );
    // The selected RPC boundary rejects invalid enum values and unknown inputs before writes.
    let client = jsonrpsee::http_client::HttpClientBuilder::default()
        .build(&endpoint)
        .unwrap();
    let unchanged: Value = client.request("record_executionModeSet", jsonrpsee::rpc_params![json!({"workspace":"test", "id":task.id, "expected":"manual", "mode":"manual", "actor":"human", "message":"No change"})]).await.unwrap();
    assert_eq!(unchanged["execution_mode"], "manual");
    for extra in [
        json!({"mode":"automatic"}),
        json!({"mode":"manual", "profile_revision":99}),
    ] {
        let mut request = json!({"workspace":"test", "id":task.id, "expected":"manual", "actor":"human", "message":"Invalid input"});
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(
            client
                .request::<Value, _>("record_executionModeSet", jsonrpsee::rpc_params![request])
                .await
                .is_err()
        );
    }
    let restarted = SqliteProjectRepository::open(&database).unwrap();
    assert_eq!(
        restarted.show_record(task.id).unwrap().execution_mode,
        forge_app::ExecutionMode::Manual
    );
    assert_eq!(restarted.list_record_updates(task.id).unwrap().len(), 3);
    server.abort();
}
