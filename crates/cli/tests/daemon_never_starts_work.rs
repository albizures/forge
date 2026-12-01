//! A running daemon starts no Agent and contacts no Herdr unless a command asks.
#[path = "support/herdr.rs"]
mod herdr;

use forge_app::{
    AgentDispatchRepository, DispatchWorkspace, ExecutionMode, ManagedWorktreeRepository,
    NewTypedRecord, Project, ProjectRepository, RecordRepository, RecordType,
    WorkspaceDispatchRepository, WorkspaceRepository,
    check_templates::{CheckCriterion, TemplateReplacement},
};
use forge_server::{DaemonConfig, ManagedLaunchInputs, serve};
use forge_store::SqliteProjectRepository;
use herdr::FakeHerdr;
use jsonrpsee::core::client::ClientT;
use serde_json::Value;
use std::{
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

/// The removed loop ran its first pass as the daemon started, so this is ample to see it act.
const OLD_LOOP_WOULD_HAVE_ACTED: Duration = Duration::from_secs(3);

/// A change made while the daemon runs had to wait for the removed loop's next 5-second pass.
const OLD_LOOP_WOULD_HAVE_PASSED_AGAIN: Duration = Duration::from_secs(8);

/// Runs the named test again from a directory holding the CLI the daemon delivers to Agents.
/// Returns whether this process is that child.
fn is_child_with_delivered_cli(test: &str) -> bool {
    if std::env::var_os("FORGE_DELIVERED_CLI_CHILD").is_some() {
        return true;
    }
    let bin = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let child = bin.path().join("forge-server");
    // Same filesystem: a link is never open for writing, so it cannot be "Text file busy".
    std::fs::hard_link(std::env::current_exe().unwrap(), &child).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_forge"), bin.path().join("forge")).unwrap();
    let output = Command::new(child)
        .args(["--exact", test, "--nocapture"])
        .env("FORGE_DELIVERED_CLI_CHILD", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

fn git(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A Workspace fully configured for dispatch, over a fake Herdr.
struct World {
    root: tempfile::TempDir,
    herdr: FakeHerdr,
    head: String,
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
        let head = git(&project, &["rev-parse", "HEAD"]);
        let socket = root.path().join("herdr.sock");
        let world = Self {
            herdr: FakeHerdr::new(&socket),
            head,
            root,
        };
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
        world.configure_dispatch(&store, &workspace, &socket);
        world
    }

    fn configure_dispatch(&self, store: &SqliteProjectRepository, workspace: &Path, socket: &Path) {
        std::fs::create_dir_all(workspace.join(".agents/profiles")).unwrap();
        std::fs::write(workspace.join(".agents/profiles/worker.md"), "---\nversion: 1\nruntime: herdr/pi\nmodel: openai/gpt-5\nthinkingLevel: low\ntools: []\n---\nWORKER BEHAVIOR").unwrap();
        let policy =
            forge_app::agent_profiles::ResourceCatalog::discover(self.root.path(), workspace)
                .unwrap()
                .resolve(workspace, ".agents/profiles/worker.md")
                .unwrap();
        for kind in [RecordType::Task, RecordType::Grilling] {
            let profile = store.register_agent_profile("test", kind, &policy).unwrap();
            store
                .select_workspace_profile("test", kind, Some(profile.revision))
                .unwrap();
            if kind == RecordType::Task {
                store
                    .replace_check_template(
                        "test/api",
                        &TemplateReplacement {
                            expected_version: 0,
                            actor: "operator".into(),
                            message: "Pin a launchable profile".into(),
                            criteria: vec![CheckCriterion {
                                name: "Implementation".into(),
                                description: "Implementation".into(),
                                profile_revision: Some(profile.revision),
                            }],
                        },
                    )
                    .unwrap();
            }
        }
        store.set_herdr_socket_path(Some(socket)).unwrap();
        let generation = store
            .workspace_dispatch_configuration("test")
            .unwrap()
            .provider_generation;
        store
            .retain_verified_workspace_binding(
                "test",
                Some(&DispatchWorkspace {
                    id: "provider-workspace".into(),
                }),
                generation,
            )
            .unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn store(&self) -> SqliteProjectRepository {
        SqliteProjectRepository::open(&self.path("store.sqlite")).unwrap()
    }

    /// An Open Dispatched Task that explicit dispatch would launch.
    fn eligible_task(&self) -> u64 {
        let store = self.store();
        let task = store
            .open_typed_record(&NewTypedRecord {
                record_type: RecordType::Task,
                body: "Deliver work".into(),
                project_slugs: vec!["test/api".into()],
                generated_by_ids: vec![],
            })
            .unwrap()
            .id;
        store.set_task_base_commit(task, &self.head).unwrap();
        store
            .set_stored_execution_mode(task, ExecutionMode::Dispatched)
            .unwrap();
        task
    }

    async fn daemon(&self) -> Running {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = probe.local_addr().unwrap();
        drop(probe);
        let control = self.path("control.sock");
        let config = DaemonConfig::managed(ManagedLaunchInputs {
            bind_addr: address.to_string(),
            store_path: self.path("store.sqlite").to_string_lossy().into_owned(),
            runtime_record_path: self.path("runtime.json").to_string_lossy().into_owned(),
            lifecycle_control_endpoint: control.to_string_lossy().into_owned(),
            lifecycle_credential: "credential".into(),
            daemon_instance_id: "instance".into(),
        })
        .unwrap();
        let server = tokio::spawn(serve(config));
        for _ in 0..250 {
            if control.exists() {
                return Running {
                    address,
                    control,
                    server,
                };
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("daemon did not start: {:?}", server.await);
    }

    /// Watches for longer than the removed loop needed to act, and sees nothing happen.
    async fn assert_left_alone(&self, task: u64, wait: Duration) {
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            assert_eq!(self.herdr.methods(), Vec::<String>::new());
            let store = self.store();
            assert_eq!(store.list_agent_assignments(task).unwrap(), vec![]);
            assert_eq!(store.worktree_claim(task).unwrap(), None);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

struct Running {
    address: SocketAddr,
    control: PathBuf,
    server: tokio::task::JoinHandle<Result<(), std::io::Error>>,
}

impl Running {
    async fn stop(self) {
        std::os::unix::net::UnixStream::connect(&self.control)
            .unwrap()
            .write_all(b"credential\n")
            .unwrap();
        tokio::time::timeout(Duration::from_secs(10), self.server)
            .await
            .expect("daemon shuts down when asked")
            .unwrap()
            .unwrap();
        assert!(!self.control.exists());
    }

    fn rpc_url(&self) -> String {
        format!("http://{}/rpc", self.address)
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

    async fn dispatch(&self, record: u64) -> Value {
        let id = record.to_string();
        self.json(&["dispatcher", "dispatch", &id, "--workspace", "test"])
            .await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_eligible_task_is_launched_only_by_explicit_dispatch() {
    if !is_child_with_delivered_cli("an_eligible_task_is_launched_only_by_explicit_dispatch") {
        return;
    }
    let world = World::new();
    let task = world.eligible_task();
    let daemon = world.daemon().await;
    world
        .assert_left_alone(task, OLD_LOOP_WOULD_HAVE_ACTED)
        .await;

    let dispatched = daemon.dispatch(task).await;
    assert_eq!(dispatched["already_assigned"], false);
    assert_eq!(dispatched["assignment"]["state"], "working");
    assert_eq!(world.herdr.calls_of("agent.start"), 1);
    assert_eq!(world.herdr.bootstraps.lock().unwrap().len(), 1);
    let store = world.store();
    assert_eq!(store.list_agent_assignments(task).unwrap().len(), 1);
    assert!(store.worktree_claim(task).unwrap().is_some());

    // The launched Agent reports idle, yet nothing watches, nudges or completes it.
    let after_launch = world.herdr.methods();
    tokio::time::sleep(OLD_LOOP_WOULD_HAVE_ACTED).await;
    assert_eq!(world.herdr.methods(), after_launch);
    assert_eq!(
        store.show_record(task).unwrap().status,
        forge_app::RecordStatus::InProgress
    );
    daemon.stop().await;
}

/// The Task keeps the mode it was created with until the command under test changes it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_a_new_task_to_dispatched_launches_nothing() {
    if !is_child_with_delivered_cli("switching_a_new_task_to_dispatched_launches_nothing") {
        return;
    }
    let world = World::new();
    let daemon = world.daemon().await;
    let opened = daemon
        .json(&["task", "open", "--body", "New", "--project", "test/api"])
        .await;
    assert_eq!(opened["execution_mode"], "manual");
    let task = opened["id"].as_u64().unwrap();
    let id = task.to_string();
    let switched = daemon
        .json(&[
            "record",
            "execution-mode",
            &id,
            "dispatched",
            "--expected",
            "manual",
            "--actor",
            "human",
            "--message",
            "Opt in",
            "--workspace",
            "test",
        ])
        .await;
    assert_eq!(switched["execution_mode"], "dispatched");
    assert_eq!(switched["status"], "open");
    world
        .assert_left_alone(task, OLD_LOOP_WOULD_HAVE_PASSED_AGAIN)
        .await;

    // Nothing but the missing request kept it from launching.
    assert_eq!(daemon.dispatch(task).await["already_assigned"], false);
    assert_eq!(world.herdr.calls_of("agent.start"), 1);
    assert_eq!(world.store().list_agent_assignments(task).unwrap().len(), 1);
    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_daemon_restart_launches_nothing() {
    if !is_child_with_delivered_cli("a_daemon_restart_launches_nothing") {
        return;
    }
    let world = World::new();
    world.daemon().await.stop().await;
    let task = world.eligible_task();

    let daemon = world.daemon().await;
    world
        .assert_left_alone(task, OLD_LOOP_WOULD_HAVE_ACTED)
        .await;

    assert_eq!(daemon.dispatch(task).await["already_assigned"], false);
    assert_eq!(world.herdr.calls_of("agent.start"), 1);
    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reconcile_is_gone_from_the_cli_and_the_rpc() {
    let world = World::new();
    let daemon = world.daemon().await;

    let output = daemon.forge(&["dispatcher", "reconcile"]).await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unrecognized subcommand 'reconcile'"),
        "{output:?}"
    );

    let client = jsonrpsee::http_client::HttpClientBuilder::default()
        .build(daemon.rpc_url())
        .unwrap();
    let error = client
        .request::<Value, _>("agentDispatch_reconcile", jsonrpsee::rpc_params![])
        .await
        .unwrap_err();
    let jsonrpsee::core::client::Error::Call(error) = error else {
        panic!("{error}");
    };
    assert_eq!(error.code(), jsonrpsee::types::error::METHOD_NOT_FOUND_CODE);
    daemon.stop().await;
}
