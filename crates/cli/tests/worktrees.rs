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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn create_again_starts_over_when_a_failed_creation_left_no_valid_checkout() {
    let world = World::new().await;
    let project = world.project_root();
    let hook = |command: &'static str| {
        let world = &world;
        async move {
            world
                .json(&[
                    "project",
                    "setup-hook",
                    "set",
                    "--project",
                    "test/api",
                    command,
                ])
                .await;
        }
    };

    // Git failed first; a stray directory now sits at the fixed path.
    let stray = world.task("Stray").await;
    world
        .refused_create(&stray, &["--base", "no-such-commit"])
        .await;
    std::fs::create_dir_all(world.checkout(&stray)).unwrap();
    std::fs::write(world.checkout(&stray).join("leftover"), "").unwrap();
    let created = world.create(&stray, &["--base", "HEAD"]).await;
    assert_eq!(created["state"], "active");
    assert!(world.checkout(&stray).join(".git").is_file());
    assert!(!world.checkout(&stray).join("leftover").exists());

    // The hook failed, then the checkout lost its Git metadata or vanished entirely.
    hook("exit 1").await;
    let broken = world.task("Broken").await;
    let vanished = world.task("Vanished").await;
    for task in [&broken, &vanished] {
        world.refused_create(task, &["--base", "HEAD"]).await;
    }
    std::fs::remove_file(world.checkout(&broken).join(".git")).unwrap();
    std::fs::remove_dir_all(world.checkout(&vanished)).unwrap();
    hook("true").await;
    for task in [&broken, &vanished] {
        let created = world.create(task, &[]).await;
        assert_eq!(created["state"], "active");
        assert_eq!(
            git_out(&world.checkout(task), &["symbolic-ref", "--short", "HEAD"]),
            format!("feat/forge-{task}")
        );
    }

    // A locked worktree is never deleted to start again.
    hook("exit 1").await;
    let locked = world.task("Locked").await;
    world.refused_create(&locked, &["--base", "HEAD"]).await;
    let checkout = world.checkout(&locked);
    git(&project, &["worktree", "lock", checkout.to_str().unwrap()]);
    std::fs::remove_file(checkout.join(".git")).unwrap();
    std::fs::write(checkout.join("work"), "kept").unwrap();
    let error = world.refused_create(&locked, &[]).await;
    assert!(error.contains("locked"), "{error}");
    assert!(checkout.join("work").exists());
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::too_many_lines)] // Each refusal, then each override.
async fn remove_refuses_unsafe_checkouts_unless_forced_and_never_deletes_branches() {
    let world = World::new().await;
    let project = world.project_root();

    // Clean, in a remote-tracking branch and Open: removed, its branch kept.
    let safe = world.task("Safe").await;
    world.create(&safe, &["--base", "HEAD"]).await;
    let checkout = world.checkout(&safe);
    let info = world.json(&["worktree", "info", &safe]).await;
    assert_eq!(
        info["blockers"],
        serde_json::json!(["head-not-in-remote-branch"])
    );
    let error = world.refused(&["worktree", "remove", &safe]).await;
    assert!(error.contains("head-not-in-remote-branch"), "{error}");
    git(
        &checkout,
        &["update-ref", "refs/remotes/origin/safe", "HEAD"],
    );
    world.json(&["worktree", "remove", &safe]).await;
    assert!(!checkout.exists());
    assert!(world.branch_exists(&format!("feat/forge-{safe}")));
    assert_eq!(
        world.json(&["worktree", "list"]).await["worktrees"],
        serde_json::json!([])
    );

    // Dirty, and In Progress: each refused alone, then forced.
    let dirty = world.task("Dirty").await;
    world.create(&dirty, &["--base", "HEAD"]).await;
    let checkout = world.checkout(&dirty);
    git(
        &checkout,
        &["update-ref", "refs/remotes/origin/dirty", "HEAD"],
    );
    std::fs::write(checkout.join("untracked"), "work").unwrap();
    let error = world.refused(&["worktree", "remove", &dirty]).await;
    assert!(error.contains("dirty"), "{error}");
    assert!(checkout.join("untracked").exists());
    std::fs::remove_file(checkout.join("untracked")).unwrap();
    world.start(&dirty).await;
    let error = world.refused(&["worktree", "remove", &dirty]).await;
    assert!(error.contains("task-in-progress"), "{error}");
    std::fs::write(checkout.join("untracked"), "work").unwrap();
    git(&checkout, &["commit", "--allow-empty", "-qm", "unpushed"]);
    let info = world.json(&["worktree", "info", &dirty]).await;
    assert_eq!(
        info["blockers"],
        serde_json::json!(["dirty", "head-not-in-remote-branch", "task-in-progress"])
    );
    world.json(&["worktree", "remove", &dirty, "--force"]).await;
    assert!(!checkout.exists());
    assert!(world.branch_exists(&format!("feat/forge-{dirty}")));
    assert_eq!(world.status(&dirty).await, "in_progress");

    // A locked worktree is never removed, even forced or with broken Git metadata.
    let locked = world.task("Locked").await;
    world.create(&locked, &["--base", "HEAD"]).await;
    let checkout = world.checkout(&locked);
    git(&project, &["worktree", "lock", checkout.to_str().unwrap()]);
    std::fs::remove_file(checkout.join(".git")).unwrap();
    let error = world
        .refused(&["worktree", "remove", &locked, "--force"])
        .await;
    assert!(error.contains("locked"), "{error}");
    assert!(checkout.exists());
    git(
        &project,
        &["worktree", "unlock", checkout.to_str().unwrap()],
    );

    // With invalid Git metadata, only --force deletes the directory raw.
    let error = world.refused(&["worktree", "remove", &locked]).await;
    assert!(error.contains("git-metadata-invalid"), "{error}");
    world
        .json(&["worktree", "remove", &locked, "--force"])
        .await;
    assert!(!checkout.exists());
    assert!(world.branch_exists(&format!("feat/forge-{locked}")));

    // When Git cannot tell whether HEAD is in a remote-tracking branch, that is unknown,
    // not a known fact, and it still refuses ordinary removal.
    let unborn = world.task("Unborn").await;
    world.create(&unborn, &["--base", "HEAD"]).await;
    git(
        &world.checkout(&unborn),
        &["checkout", "-q", "--orphan", "fresh"],
    );
    let info = world.json(&["worktree", "info", &unborn]).await;
    assert_eq!(
        info["facts"],
        serde_json::json!(["clean", "head-containment-unknown"])
    );
    let error = world.refused(&["worktree", "remove", &unborn]).await;
    assert!(error.contains("head-containment-unknown"), "{error}");
    world
        .json(&["worktree", "remove", &unborn, "--force"])
        .await;

    // A vanished checkout has nothing to lose: removed without --force, and created again.
    let vanished = world.task("Vanished").await;
    world.create(&vanished, &["--base", "HEAD"]).await;
    std::fs::remove_dir_all(world.checkout(&vanished)).unwrap();
    world.json(&["worktree", "remove", &vanished]).await;
    assert_eq!(
        world.json(&["worktree", "list"]).await["worktrees"],
        serde_json::json!([])
    );
    world.create(&vanished, &[]).await;
    assert!(world.checkout(&vanished).join(".git").is_file());
    world
        .json(&["worktree", "remove", &vanished, "--force"])
        .await;

    // A failed creation's claim is cleared by remove too.
    let failed = world.task("Failed").await;
    world
        .json(&[
            "project",
            "setup-hook",
            "set",
            "--project",
            "test/api",
            "exit 3",
        ])
        .await;
    world.refused_create(&failed, &["--base", "HEAD"]).await;
    world
        .json(&["worktree", "remove", &failed, "--force"])
        .await;
    assert_eq!(
        world.json(&["worktree", "list"]).await["worktrees"],
        serde_json::json!([])
    );
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_doctor_and_recover_show_and_adopt_without_repairing() {
    let world = World::new().await;
    let project = world.project_root();
    for gone in [
        &["worktree", "list", "--all"][..],
        &["worktree", "doctor", "--repair"][..],
        &["worktree", "recover", "1", "--confirm-no-active-agent"][..],
    ] {
        let error = world.refused(gone).await;
        assert!(error.contains("unexpected argument"), "{gone:?}: {error}");
    }

    // list shows every claim with its Task's status and safety.
    let active = world.task("Active").await;
    world.create(&active, &["--base", "HEAD"]).await;
    world.start(&active).await;
    let failed = world.task("Failed").await;
    world
        .json(&[
            "project",
            "setup-hook",
            "set",
            "--project",
            "test/api",
            "exit 1",
        ])
        .await;
    world.refused_create(&failed, &["--base", "HEAD"]).await;
    world
        .json(&["project", "setup-hook", "clear", "--project", "test/api"])
        .await;
    let listed = world.json(&["worktree", "list"]).await["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["record_id"].to_string(),
                w["state"].as_str().unwrap().to_owned(),
                w["record_status"].as_str().unwrap().to_owned(),
                w["removable"].as_bool().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        [
            (active.clone(), "active".into(), "in_progress".into(), false),
            (
                failed.clone(),
                "cleanup-required".into(),
                "open".into(),
                false
            ),
        ]
    );

    // doctor reports broken claims, missing checkouts and unclaimed directories, and
    // changes none of them.
    std::fs::remove_dir_all(world.checkout(&active)).unwrap();
    let adopted = world.task("Adopted").await;
    let manual = world.checkout(&adopted);
    git(
        &project,
        &["worktree", "add", "-b", "by-hand", manual.to_str().unwrap()],
    );
    let doctor = world.json(&["worktree", "doctor"]).await;
    let problems = doctor["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["record_id"].to_string())
        .collect::<Vec<_>>();
    assert_eq!(problems, [active.clone(), failed.clone()]);
    assert_eq!(
        doctor["problems"][0]["facts"],
        serde_json::json!(["checkout-missing", "task-in-progress"])
    );
    assert_eq!(
        doctor["unclaimed"],
        serde_json::json!([manual.to_str().unwrap()])
    );
    assert_eq!(world.json(&["worktree", "doctor"]).await, doctor);

    // recover adopts the unclaimed checkout of the Project's repository, as it is.
    let recovered = world.json(&["worktree", "recover", &adopted]).await;
    assert_eq!(recovered["state"], "active");
    assert_eq!(recovered["path"], manual.to_str().unwrap());
    assert_eq!(
        git_out(&manual, &["symbolic-ref", "--short", "HEAD"]),
        "by-hand"
    );
    assert_eq!(
        world.json(&["worktree", "doctor"]).await["unclaimed"],
        serde_json::json!([])
    );

    // A checkout of another repository at the fixed path is not adopted.
    let foreign = world.task("Foreign").await;
    let other = world.checkout(&foreign);
    std::fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);
    let error = world.refused(&["worktree", "recover", &foreign]).await;
    assert!(error.contains("repository"), "{error}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn setup_hook_show_prints_what_set_and_clear_left() {
    let world = World::new().await;
    let show = ["project", "setup-hook", "show", "--project", "test/api"];
    assert_eq!(
        world.json(&show).await,
        serde_json::json!({"project_slug": "test/api", "hook": null})
    );
    world
        .json(&[
            "project",
            "setup-hook",
            "set",
            "--project",
            "test/api",
            "make setup",
        ])
        .await;
    assert_eq!(world.json(&show).await["hook"], "make setup");
    let human = world.forge(&show).await;
    assert!(human.status.success());
    world
        .json(&["project", "setup-hook", "clear", "--project", "test/api"])
        .await;
    assert_eq!(world.json(&show).await["hook"], serde_json::Value::Null);
    let error = world
        .refused(&["project", "setup-hook", "show", "--project", "test/missing"])
        .await;
    assert!(error.contains("does not exist"), "{error}");
    world.stop().await;
}

impl World {
    /// Runs `forge` in `cwd` with only the daemon's URL added.
    async fn forge_in(&self, cwd: &Path, args: &[&str]) -> std::process::Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_forge"));
        command
            .current_dir(cwd)
            .args(args)
            .args(["--server-url", &self.daemon.rpc_url()]);
        tokio::task::spawn_blocking(move || command.output().unwrap())
            .await
            .unwrap()
    }
}

/// A main checkout with an `origin`, as `forge add project` requires.
fn repository(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    git(path, &["init", "-q"]);
    git(
        path,
        &["remote", "add", "origin", "https://example.test/x.git"],
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_project_or_workspace_root_lies_under_a_folder_named_forge() {
    let world = World::new().await;
    let base = world.root.path().canonicalize().unwrap();
    let workspace = base.join("workspace");
    let refused = |output: std::process::Output| {
        assert!(!output.status.success(), "{output:?}");
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(error.contains(".forge"), "{error}");
    };

    // Any folder named .forge, not only .forge/worktrees, and also through a symlink.
    for (folder, slug) in [
        (workspace.join(".forge/tools"), "tools"),
        (workspace.join("nested/.forge/deep/repo"), "deep"),
    ] {
        repository(&folder);
        refused(
            world
                .forge_in(
                    &folder,
                    &["add", "project", ".", slug, "--workspace", "test"],
                )
                .await,
        );
        let alias = workspace.join(format!("alias-{slug}"));
        std::os::unix::fs::symlink(&folder, &alias).unwrap();
        refused(
            world
                .forge_in(
                    &alias,
                    &["add", "project", ".", slug, "--workspace", "test"],
                )
                .await,
        );
    }
    let plain = workspace.join("plain");
    repository(&plain);
    let output = world
        .forge_in(
            &plain,
            &["add", "project", ".", "plain", "--workspace", "test"],
        )
        .await;
    assert!(output.status.success(), "{output:?}");

    // Workspace roots follow the same rule.
    let hidden = base.join("elsewhere/.forge/root");
    std::fs::create_dir_all(&hidden).unwrap();
    std::os::unix::fs::symlink(&hidden, base.join("link")).unwrap();
    for root in [hidden.clone(), base.join("link")] {
        refused(
            world
                .forge_in(
                    &base,
                    &[
                        "workspace",
                        "add",
                        "hidden",
                        "--root",
                        root.to_str().unwrap(),
                    ],
                )
                .await,
        );
    }
    let open = base.join("elsewhere/open");
    std::fs::create_dir_all(&open).unwrap();
    let output = world
        .forge_in(
            &base,
            &["workspace", "add", "open", "--root", open.to_str().unwrap()],
        )
        .await;
    assert!(output.status.success(), "{output:?}");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inside_a_claimed_worktree_forge_selects_the_claims_project() {
    let world = World::new().await;
    let workspace = world.root.path().canonicalize().unwrap().join("workspace");
    // A Project at the Workspace root contains every checkout path.
    repository(&workspace);
    let output = world
        .forge_in(
            &workspace,
            &["add", "project", ".", "root", "--workspace", "test"],
        )
        .await;
    assert!(output.status.success(), "{output:?}");
    let task = world.task("Claimed").await;
    world.create(&task, &["--base", "HEAD"]).await;
    let checkout = world.checkout(&task);
    let inside = checkout.join("src");
    std::fs::create_dir_all(&inside).unwrap();

    let here = world.forge_in(&inside, &["here", "--json"]).await;
    assert!(here.status.success(), "{here:?}");
    let here: Value = serde_json::from_slice(&here.stdout).unwrap();
    assert_eq!(here["reference"], "test/api");
    // Elsewhere, today's rule holds: the deepest registered root.
    let here = world.forge_in(&workspace, &["here", "--json"]).await;
    let here: Value = serde_json::from_slice(&here.stdout).unwrap();
    assert_eq!(here["reference"], "test/root");
    world.stop().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn placement_is_fixed_and_a_redirecting_symlink_is_refused_before_any_effect() {
    let world = World::new().await;
    let base = world.root.path().canonicalize().unwrap();
    let workspace = base.join("workspace");
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let task = world.task("Placed").await;
    for option in ["--path", "--root", "--worktree-root"] {
        let error = world
            .refused_create(&task, &["--base", "HEAD", option, "/tmp/escape"])
            .await;
        assert!(error.contains("unexpected argument"), "{error}");
    }
    for extra in [
        serde_json::json!({"path": outside.to_str().unwrap()}),
        serde_json::json!({"root": outside.to_str().unwrap()}),
        serde_json::json!({"include_all": true}),
    ] {
        let mut request = serde_json::json!({"workspace": "test", "record_id": task.parse::<u64>().unwrap(), "base": "HEAD"});
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        world.rpc("worktree_create", request).await;
    }
    assert!(!world.checkout(&task).exists());

    // A symlink anywhere on the fixed path, dangling or not, is refused before Git runs.
    for (index, component) in [
        ".forge",
        ".forge/worktrees",
        ".forge/worktrees/api",
        ".forge/worktrees/api/RECORD",
    ]
    .iter()
    .enumerate()
    {
        let task = world.task("Redirected").await;
        let link = workspace.join(component.replace("RECORD", &task));
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        let target = if index == 1 {
            outside.join("missing")
        } else {
            outside.clone()
        };
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let branch = format!("redirected-{index}");
        let error = world
            .refused_create(&task, &["--branch", &branch, "--base", "HEAD"])
            .await;
        assert!(error.contains("symlink"), "{error}");
        assert!(!world.branch_exists(&branch));
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
        let error = world.refused(&["worktree", "recover", &task]).await;
        assert!(error.contains("symlink"), "{error}");
        std::fs::remove_file(link).unwrap();
    }

    // A checkout moved away behind a symlink is never deleted; only --force clears the claim.
    let task = world.task("Moved").await;
    world.create(&task, &["--base", "HEAD"]).await;
    let checkout = world.checkout(&task);
    let moved = outside.join("moved");
    std::fs::rename(&checkout, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &checkout).unwrap();
    let error = world.refused(&["worktree", "remove", &task]).await;
    assert!(error.contains("placement-invalid"), "{error}");
    world.json(&["worktree", "remove", &task, "--force"]).await;
    assert_eq!(
        world.json(&["worktree", "list"]).await["worktrees"],
        serde_json::json!([])
    );
    assert!(moved.join(".git").exists());
    assert!(checkout.is_symlink());
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_workspace_sees_and_changes_only_its_own_worktrees() {
    let world = World::new().await;
    let base = world.root.path().canonicalize().unwrap();
    let two = base.join("two");
    repository(&two);
    git(
        &two,
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.test",
            "commit",
            "--allow-empty",
            "-qm",
            "base",
        ],
    );
    for args in [
        &["workspace", "add", "two", "--root", two.to_str().unwrap()][..],
        &["add", "project", ".", "api", "--workspace", "two"][..],
    ] {
        let output = world.forge_in(&two, args).await;
        assert!(output.status.success(), "{output:?}");
    }
    world
        .json(&[
            "project",
            "setup-hook",
            "set",
            "--project",
            "test/api",
            "touch hook-ran",
        ])
        .await;
    let mine = world.task("Mine").await;
    let theirs = world
        .forge_in(
            &two,
            &[
                "task",
                "open",
                "--body",
                "Theirs",
                "--project",
                "two/api",
                "--json",
            ],
        )
        .await;
    let theirs: Value = serde_json::from_slice(&theirs.stdout).unwrap();
    let theirs = theirs["id"].to_string();

    // Another Workspace's Task is not found from this one.
    let error = world.refused_create(&theirs, &["--base", "HEAD"]).await;
    assert!(error.contains("Workspace"), "{error}");
    world.create(&mine, &["--base", "HEAD"]).await;
    assert!(world.checkout(&mine).join("hook-ran").exists());
    let created = world
        .forge_in(
            &two,
            &["worktree", "create", &theirs, "--base", "HEAD", "--json"],
        )
        .await;
    assert!(created.status.success(), "{created:?}");
    let created: Value = serde_json::from_slice(&created.stdout).unwrap();
    let path = two.join(".forge/worktrees/api").join(&theirs);
    assert_eq!(created["path"], path.to_str().unwrap());
    assert!(!path.join("hook-ran").exists());

    let listed = world.json(&["worktree", "list"]).await;
    assert_eq!(listed["worktrees"].as_array().unwrap().len(), 1, "{listed}");
    let error = world.refused(&["worktree", "info", &theirs]).await;
    assert!(error.contains("Workspace"), "{error}");
    let error = world
        .refused(&["worktree", "remove", &theirs, "--force"])
        .await;
    assert!(error.contains("Workspace"), "{error}");
    assert!(path.exists());
    world.stop().await;
}
