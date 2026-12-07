//! Interrupted creates: a failed git step leaves a Managed Worktree `cleanup-required`, a crash
//! leaves it `creating`, and rerunning `create` repairs either.
use crate::support::{
    DaemonProcess, Fault, GitWrapper, INJECTED, SLOW, World, arg, branch, git, repository, short,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A Workspace `factory` with the Project `forge`, whose Repository has an `origin` and a branch
/// `old`.
fn factory(world: &World) -> (PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world.remote(&forge);
    git(&forge, &["branch", "old", "HEAD"]);
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "forge", "forge"])
        .ok();
    (root, forge)
}

/// A World whose in-process daemon runs git through a wrapper that can fail `worktree add`.
fn faulty() -> (World, GitWrapper) {
    let mut world = World::without_daemon();
    let wrapper = GitWrapper::install(&world, "worktree add");
    world.start_with_git(wrapper.path());
    (world, wrapper)
}

fn worktree_path(root: &Path, slug: &str, id: &str) -> PathBuf {
    root.join(".forge-workspaces").join(slug).join(id)
}

/// The paths of a Repository's linked worktrees, as git has them registered.
fn registered(repository: &Path) -> Vec<String> {
    git(repository, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .skip(1)
        .map(str::to_owned)
        .collect()
}

fn state(world: &World, root: &Path, id: &str) -> Value {
    world
        .person()
        .in_directory(root)
        .json(&["worktree", "info", "forge", id])["worktree"]["state"]
        .clone()
}

/// Once the daemon has a request, the CLI waits for its answer however long git takes: only
/// reaching the daemon is retried for a bounded time.
#[test]
fn a_slow_worktree_add_is_waited_for() {
    let (world, wrapper) = faulty();
    let (root, forge) = factory(&world);
    wrapper.set(Fault::Slow);
    let started = std::time::Instant::now();
    let person = world.person().in_directory(&root);
    let created = person.run_with(
        short(),
        &[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main", "--json",
        ],
    );
    let created: Value = serde_json::from_str(&created.ok()).unwrap();
    assert!(started.elapsed() >= SLOW);
    assert!(SLOW > short().unavailable * 2);
    assert_eq!(created["created"], true);
    assert_eq!(created["worktree"]["state"], "ready");
    assert_eq!(
        registered(&forge),
        [arg(&worktree_path(&root, "forge", "t1"))]
    );
}

#[test]
fn a_failing_worktree_add_leaves_the_worktree_cleanup_required_with_gits_text() {
    let (world, wrapper) = faulty();
    let (root, forge) = factory(&world);
    wrapper.set(Fault::Fail);
    let person = world.person().in_directory(&root);
    let message = person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main", "--json",
        ])
        .refused_json(1, "git-failed");
    assert_eq!(
        message,
        format!("git could not make the Managed Worktree factory/forge t1. git said: {INJECTED}")
    );
    assert_eq!(state(&world, &root, "t1"), "cleanup-required");
    let path = worktree_path(&root, "forge", "t1");
    assert_eq!(
        person.json(&["worktree", "list"]),
        json!({"workspace": "factory", "worktrees": [{
            "project": "factory/forge",
            "workspace": "factory",
            "slug": "forge",
            "id": "t1",
            "path": arg(&path),
            "state": "cleanup-required",
            "branch": null,
            "safety": {"facts": ["checkout-missing"], "blockers": [], "removable": true},
        }]})
    );
    let listed = person.run(&["worktree", "list"]).ok();
    assert!(
        listed.contains("factory/forge  t1        cleanup-required"),
        "{listed}"
    );
    assert!(!path.exists());
    assert_eq!(registered(&forge), Vec::<String>::new());
}

#[test]
fn rerunning_create_deletes_the_leftover_and_its_stale_registration_and_starts_again() {
    let (world, wrapper) = faulty();
    let (root, forge) = factory(&world);
    let person = world.person().in_directory(&root);
    let create = |id: &str, args: &[&str]| {
        person.run(&[&["worktree", "create", "forge", id], args, &["--json"]].concat())
    };
    // git made the worktree and its registration, then failed.
    wrapper.set(Fault::FailAfter);
    create("t1", &["--branch", "old"]).refused_json(1, "git-failed");
    let t1 = worktree_path(&root, "forge", "t1");
    std::fs::write(t1.join("half-made.txt"), "left over").unwrap();
    assert_eq!(registered(&forge), [arg(&t1)]);
    // git failed before it made anything, and something was left at the path since.
    wrapper.set(Fault::Fail);
    create("t2", &["--branch", "b2", "--base", "main"]).refused_json(1, "git-failed");
    let t2 = worktree_path(&root, "forge", "t2");
    std::fs::create_dir_all(t2.join("deep")).unwrap();
    std::fs::write(t2.join("deep/stray.txt"), "left over").unwrap();
    assert_eq!(state(&world, &root, "t1"), "cleanup-required");
    assert_eq!(state(&world, &root, "t2"), "cleanup-required");

    wrapper.set(Fault::None);
    let repaired = serde_json::from_str::<Value>(&create("t1", &["--branch", "old"]).ok()).unwrap();
    assert_eq!(
        repaired,
        json!({
            "worktree": {
                "project": "factory/forge",
                "workspace": "factory",
                "slug": "forge",
                "id": "t1",
                "path": arg(&t1),
                "state": "ready",
                "branch": "old",
                "safety": {
                    "facts": ["clean", "head-in-remote-branch"],
                    "blockers": [],
                    "removable": true,
                },
            },
            "created": true,
        })
    );
    assert!(!t1.join("half-made.txt").exists());
    assert_eq!(branch(&t1), "old");
    let repaired =
        serde_json::from_str::<Value>(&create("t2", &["--branch", "b2", "--base", "main"]).ok())
            .unwrap();
    assert_eq!(repaired["worktree"]["state"], "ready");
    assert!(!t2.join("deep").exists());
    assert_eq!(branch(&t2), "b2");
    // One registration each, for the worktrees made now.
    assert_eq!(registered(&forge), [arg(&t1), arg(&t2)]);
}

#[test]
fn a_repaired_worktree_of_a_project_with_a_setup_hook_is_hook_pending() {
    let (world, wrapper) = faulty();
    let root = world.workspace("factory");
    repository(&root.join("tools"));
    let person = world.person().in_directory(&root);
    person
        .run(&["project", "add", "tools", "tools", "--setup-hook", "true"])
        .ok();
    // Without running the hook, which would make it ready.
    let create = || {
        person.run(&[
            "worktree",
            "create",
            "tools",
            "t1",
            "--branch",
            "b1",
            "--base",
            "main",
            "--json",
            "--no-hook",
        ])
    };
    wrapper.set(Fault::Fail);
    create().refused_json(1, "git-failed");
    wrapper.set(Fault::None);
    let repaired: Value = serde_json::from_str(&create().ok()).unwrap();
    assert_eq!(repaired["worktree"]["state"], "hook-pending");
    assert_eq!(repaired["worktree"]["branch"], "b1");
}

#[test]
fn a_locked_leftover_or_a_redirected_path_is_never_deleted_by_a_repair() {
    let (world, wrapper) = faulty();
    let (root, forge) = factory(&world);
    let person = world.person().in_directory(&root);
    let create = |id: &str, branch: &str| {
        person.run(&[
            "worktree", "create", "forge", id, "--branch", branch, "--base", "main", "--json",
        ])
    };
    wrapper.set(Fault::FailAfter);
    create("t1", "b1").refused_json(1, "git-failed");
    create("t2", "b2").refused_json(1, "git-failed");
    wrapper.set(Fault::None);

    // Locked by hand.
    let t1 = worktree_path(&root, "forge", "t1");
    std::fs::write(t1.join("work.txt"), "mine").unwrap();
    git(&forge, &["worktree", "lock", "--reason", "mine", arg(&t1)]);
    let message = person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--json",
        ])
        .refused_json(1, "worktree-locked");
    assert_eq!(
        message,
        format!(
            "git has the worktree at {0} locked, so nothing deletes it. Unlock it with git -C {1} worktree unlock {0} first, or move what you need out of it.",
            arg(&t1),
            arg(&forge)
        )
    );
    assert_eq!(
        std::fs::read_to_string(t1.join("work.txt")).unwrap(),
        "mine"
    );
    assert_eq!(state(&world, &root, "t1"), "cleanup-required");
    // Locked, with its folder already gone: its registration stays too.
    std::fs::remove_dir_all(&t1).unwrap();
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--json",
        ])
        .refused_json(1, "worktree-locked");
    assert!(registered(&forge).contains(&arg(&t1).to_owned()));

    // Moved elsewhere and linked back.
    let t2 = worktree_path(&root, "forge", "t2");
    let elsewhere = world.root().join("work/elsewhere");
    std::fs::rename(&t2, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &t2).unwrap();
    person
        .run(&[
            "worktree", "create", "forge", "t2", "--branch", "b2", "--json",
        ])
        .refused_json(1, "placement-invalid");
    assert!(elsewhere.join(".git").is_file());
    assert!(t2.is_symlink());
    assert_eq!(state(&world, &root, "t2"), "cleanup-required");
}

#[test]
fn a_create_interrupted_by_a_killed_daemon_is_left_creating_and_repaired_by_the_next() {
    let world = World::without_daemon();
    // The daemon finds `git` on its PATH, which holds only the wrapper.
    let wrapper = GitWrapper::install(&world, "worktree add");
    let daemon = world.daemon_process();
    let (root, forge) = factory(&world);
    wrapper.set(Fault::Hang);
    let mut interrupted = world
        .person()
        .in_directory(&root)
        .command(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    wrapper.wait_until_hanging();
    daemon.kill();
    interrupted.kill().unwrap();
    interrupted.wait().unwrap();
    // Something the interrupted create could have left.
    let t1 = worktree_path(&root, "forge", "t1");
    std::fs::create_dir_all(&t1).unwrap();
    std::fs::write(t1.join("partial.txt"), "left over").unwrap();

    wrapper.set(Fault::None);
    let _fresh: DaemonProcess = world.daemon_process();
    let person = world.person().in_directory(&root);
    assert_eq!(state(&world, &root, "t1"), "creating");
    let repaired = person.json(&[
        "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
    ]);
    assert_eq!(repaired["worktree"]["state"], "ready");
    assert_eq!(repaired["created"], true);
    assert!(!t1.join("partial.txt").exists());
    assert_eq!(branch(&t1), "b1");
    assert_eq!(registered(&forge), [arg(&t1)]);
}
