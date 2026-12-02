//! Managed Worktrees and Setup Hooks as tracker features, through the real daemon and CLI
//! with temporary Git repositories. Nothing here needs a network.
#[path = "support/daemon.rs"]
mod daemon;
#[path = "support/world.rs"]
mod world;

use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use world::{World, git};

/// Runs Git in `directory` and returns its trimmed standard output.
fn git_out(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().into()
}

impl World {
    /// The fixed path of a Task's checkout in Workspace `test`, Project `api`.
    fn checkout(&self, task: &str) -> PathBuf {
        self.root
            .path()
            .canonicalize()
            .unwrap()
            .join("workspace/.forge/worktrees/api")
            .join(task)
    }

    fn branch_exists(&self, branch: &str) -> bool {
        !git_out(&self.project_root(), &["branch", "--list", branch]).is_empty()
    }

    async fn create(&self, task: &str, extra: &[&str]) -> Value {
        let mut args = vec!["worktree", "create", task];
        args.extend_from_slice(extra);
        self.json(&args).await
    }

    async fn refused_create(&self, task: &str, extra: &[&str]) -> String {
        let mut args = vec!["worktree", "create", task];
        args.extend_from_slice(extra);
        self.refused(&args).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn create_works_on_open_and_in_progress_tasks_and_checks_out_existing_branches() {
    let world = World::new().await;
    let project = world.project_root();

    // A new branch needs a starting point; nothing is created without one.
    let open = world.task("Open").await;
    let error = world.refused_create(&open, &[]).await;
    assert!(error.contains("--base"), "{error}");
    assert!(!world.checkout(&open).exists());
    assert!(!world.branch_exists(&format!("feat/forge-{open}")));
    let created = world.create(&open, &["--base", "HEAD"]).await;
    assert_eq!(created["path"], world.checkout(&open).to_str().unwrap());
    assert_eq!(created["state"], "active");
    assert_eq!(created["record_status"], "open");
    assert_eq!(
        git_out(&world.checkout(&open), &["symbolic-ref", "--short", "HEAD"]),
        format!("feat/forge-{open}")
    );

    // An existing branch is checked out as it is, and giving --base then is refused.
    let started = world.task("In Progress").await;
    world.start(&started).await;
    git(&project, &["branch", "predecessor"]);
    git(
        &project,
        &["commit", "--allow-empty", "-qm", "after predecessor"],
    );
    let error = world
        .refused_create(&started, &["--branch", "predecessor", "--base", "HEAD"])
        .await;
    assert!(error.contains("--base"), "{error}");
    assert!(!world.checkout(&started).exists());
    world.create(&started, &["--branch", "predecessor"]).await;
    let checkout = world.checkout(&started);
    assert_eq!(
        git_out(&checkout, &["symbolic-ref", "--short", "HEAD"]),
        "predecessor"
    );
    assert_eq!(
        git_out(&checkout, &["rev-parse", "HEAD"]),
        git_out(&project, &["rev-parse", "predecessor"])
    );

    // Done is refused.
    let done = world.task("Done").await;
    world
        .json(&["record", "done", &done, "--message", "Elsewhere"])
        .await;
    let error = world.refused_create(&done, &["--base", "HEAD"]).await;
    assert!(error.contains("Done"), "{error}");
    assert!(!world.checkout(&done).exists());

    // Forge stores neither the branch nor the base.
    let c = rusqlite::Connection::open(world.root.path().join("store.sqlite")).unwrap();
    let columns: Vec<String> = c
        .prepare("SELECT name FROM pragma_table_info('worktree_claims')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(columns, ["record_id", "project_slug", "path", "state"]);
    let info = world.json(&["worktree", "info", &started]).await;
    assert!(
        info.get("branch").is_none() && info.get("base").is_none(),
        "{info}"
    );
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_creation_keeps_its_checkout_and_create_again_reruns_the_hook() {
    let world = World::new().await;
    let task = world.task("Hooked").await;

    // Git's own text comes back, and nothing is left behind.
    let error = world
        .refused_create(&task, &["--base", "no-such-commit"])
        .await;
    assert!(error.contains("no-such-commit"), "{error}");
    assert!(!world.checkout(&task).exists());

    // A failing hook: the checkout stays, and the error ends with the hook's output.
    let runs = world.root.path().join("runs");
    let hook = format!(
        "echo run >> '{}'; for n in $(seq 1 40); do echo line-$n; done; test -f ok",
        runs.display()
    );
    world
        .json(&[
            "project",
            "setup-hook",
            "set",
            "--project",
            "test/api",
            &hook,
        ])
        .await;
    let error = world.refused_create(&task, &["--base", "HEAD"]).await;
    assert!(error.contains("line-40"), "{error}");
    assert!(!error.contains("line-1\n"), "{error}");
    let checkout = world.checkout(&task);
    assert!(checkout.join(".git").is_file());
    std::fs::write(checkout.join("work"), "kept").unwrap();
    let info = world.json(&["worktree", "info", &task]).await;
    assert_eq!(info["state"], "cleanup-required");

    // Running create again reruns the hook in the same checkout and deletes nothing.
    std::fs::write(checkout.join("ok"), "").unwrap();
    let created = world.create(&task, &["--base", "HEAD"]).await;
    assert_eq!(created["state"], "active");
    assert_eq!(
        std::fs::read_to_string(checkout.join("work")).unwrap(),
        "kept"
    );
    assert_eq!(std::fs::read_to_string(&runs).unwrap(), "run\nrun\n");

    // Nothing was posted on the Task.
    let comments = world.json(&["record", "comments", &task]).await;
    assert_eq!(comments["comments"], serde_json::json!([]), "{comments}");
    world.stop().await;
}
