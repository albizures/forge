//! A Workspace `test` with one Project `test/api`, served by a real daemon and driven by
//! the real `forge` CLI.
#![allow(dead_code)] // Each test binary uses the parts it needs.
use crate::daemon::RunningDaemon;
use forge_records_app::{Project, ProjectRepository, WorkspaceRepository};
use forge_records_store::SqliteProjectRepository;
use jsonrpsee::core::client::ClientT;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub fn git(directory: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// A Workspace `test` with one Project `test/api`, served by a real daemon.
pub struct World {
    pub root: tempfile::TempDir,
    pub daemon: RunningDaemon,
}

impl World {
    pub async fn new() -> Self {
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

    pub fn project_root(&self) -> PathBuf {
        self.root.path().join("workspace").join("api")
    }

    pub async fn forge(&self, args: &[&str]) -> Output {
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

    pub async fn json(&self, args: &[&str]) -> Value {
        let output = self.forge(args).await;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// Runs a command that must fail and returns what it printed on stderr.
    pub async fn refused(&self, args: &[&str]) -> String {
        let output = self.forge(args).await;
        assert!(!output.status.success(), "{args:?} succeeded: {output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    pub async fn open(&self, args: &[&str]) -> String {
        self.json(args).await["id"].as_u64().unwrap().to_string()
    }

    pub async fn task(&self, body: &str) -> String {
        self.open(&["task", "open", "--body", body, "--project", "test/api"])
            .await
    }

    pub async fn spec(&self, body: &str) -> String {
        self.open(&["spec", "open", "--body", body, "--project", "test/api"])
            .await
    }

    pub async fn under_spec(&self, spec: &str, body: &str) -> String {
        self.open(&["task", "under-spec", "--spec", spec, "--body", body])
            .await
    }

    pub async fn generic(&self, body: &str) -> String {
        self.open(&["record", "open", "--body", body, "--no-projects"])
            .await
    }

    pub async fn show(&self, record: &str) -> Value {
        self.json(&["record", "show", record]).await
    }

    pub async fn status(&self, record: &str) -> String {
        self.show(record).await["status"].as_str().unwrap().into()
    }

    pub async fn updates(&self, record: &str) -> Vec<Value> {
        self.json(&["record", "updates", record]).await["updates"]
            .as_array()
            .unwrap()
            .clone()
    }

    pub async fn start(&self, record: &str) {
        self.json(&["record", "start", record]).await;
    }

    pub async fn done(&self, record: &str) {
        self.json(&["record", "done", record]).await;
    }

    /// Makes `from` wait for `to`.
    pub async fn relate(&self, from: &str, to: &str) -> Value {
        self.json(&["record", "relate", from, "--kind", "waits-for", "--to", to])
            .await
    }

    pub async fn rpc(&self, method: &str, params: Value) -> jsonrpsee::core::client::Error {
        let client = jsonrpsee::http_client::HttpClientBuilder::default()
            .build(self.daemon.rpc_url())
            .unwrap();
        client
            .request::<Value, _>(method, jsonrpsee::rpc_params![params])
            .await
            .unwrap_err()
    }

    pub async fn stop(self) {
        self.daemon.stop().await;
    }
}
