//! The Worktree Safety Assessment in `info` and `list`, and `remove` with and without `--force`.
use crate::support::{World, arg, git, repository};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A Workspace `factory` with the Project `forge`, whose Repository has an `origin`, and one
/// Managed Worktree `t1` on a new branch `b1` from `main`. Returns the root, the Repository and
/// the worktree's path.
fn factory(world: &World) -> (PathBuf, PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world.remote(&forge);
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
        ])
        .ok();
    let path = root.join(".forge-workspaces/forge/t1");
    (root, forge, path)
}

fn safety(world: &World, root: &Path) -> Value {
    world
        .person()
        .in_directory(root)
        .json(&["worktree", "info", "forge", "t1"])["worktree"]["safety"]
        .clone()
}

fn assessed(facts: &[&str], blockers: &[&str]) -> Value {
    json!({"facts": facts, "blockers": blockers, "removable": blockers.is_empty()})
}

#[test]
fn a_clean_pushed_worktree_is_removable() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    assert_eq!(
        safety(&world, &root),
        assessed(&["clean", "head-in-remote-branch"], &[])
    );
    let person = world.person().in_directory(&root);
    let info = person.run(&["worktree", "info", "forge", "t1"]).ok();
    assert!(
        info.ends_with("\nsafety       clean, head-in-remote-branch: removable\n"),
        "{info}"
    );
    std::fs::write(path.join("work.txt"), "work").unwrap();
    git(&path, &["add", "work.txt"]);
    git(&path, &["commit", "-q", "-m", "work"]);
    let info = person.run(&["worktree", "info", "forge", "t1"]).ok();
    assert!(
        info.ends_with("\nsafety       clean, head-not-in-remote-branch: blocked by head-not-in-remote-branch\n"),
        "{info}"
    );
    let listed = person.run(&["worktree", "list"]).ok();
    assert_eq!(
        listed,
        format!(
            "PROJECT        WORKTREE  STATE  BRANCH  SAFETY                              PATH\n\
             factory/forge  t1        ready  b1      blocked: head-not-in-remote-branch  {}\n",
            arg(&path)
        )
    );
}

/// The worktree's safety as `list` shows it.
fn listed_safety(world: &World, root: &Path) -> Value {
    let listed = world
        .person()
        .in_directory(root)
        .json(&["worktree", "list"]);
    listed["worktrees"][0]["safety"].clone()
}

/// Asserts the assessment in both `info` and `list`.
#[track_caller]
fn assert_safety(world: &World, root: &Path, facts: &[&str], blockers: &[&str]) {
    let expected = assessed(facts, blockers);
    assert_eq!(safety(world, root), expected);
    assert_eq!(listed_safety(world, root), expected);
}

#[test]
fn a_change_to_a_tracked_file_is_dirty() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    std::fs::write(forge.join("tracked.txt"), "one").unwrap();
    git(&forge, &["add", "tracked.txt"]);
    git(&forge, &["commit", "-q", "-m", "tracked"]);
    git(&forge, &["push", "-q", "origin", "main"]);
    git(&path, &["merge", "-q", "--ff-only", "main"]);
    assert_safety(&world, &root, &["clean", "head-in-remote-branch"], &[]);
    std::fs::write(path.join("tracked.txt"), "two").unwrap();
    assert_safety(
        &world,
        &root,
        &["dirty", "head-in-remote-branch"],
        &["dirty"],
    );
    // Staged is dirty too.
    git(&path, &["add", "tracked.txt"]);
    assert_safety(
        &world,
        &root,
        &["dirty", "head-in-remote-branch"],
        &["dirty"],
    );
}

#[test]
fn an_untracked_file_is_dirty_whatever_the_configuration_hides_and_an_ignored_one_is_not() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    // The user's configuration would hide it from a plain `git status`.
    git(&forge, &["config", "status.showUntrackedFiles", "no"]);
    std::fs::create_dir(path.join("deep")).unwrap();
    std::fs::write(path.join("deep/new.txt"), "new").unwrap();
    assert_safety(
        &world,
        &root,
        &["dirty", "head-in-remote-branch"],
        &["dirty"],
    );
    std::fs::remove_dir_all(path.join("deep")).unwrap();
    std::fs::write(path.join("ignored.log"), "noise").unwrap();
    let exclude = git(&path, &["rev-parse", "--git-path", "info/exclude"]);
    let exclude = path.join(exclude);
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    std::fs::write(&exclude, "*.log\n").unwrap();
    assert_safety(&world, &root, &["clean", "head-in-remote-branch"], &[]);
}

#[test]
fn a_tracked_file_git_was_told_not_to_look_at_is_dirty() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    for file in ["a.txt", "b.txt"] {
        std::fs::write(forge.join(file), "one").unwrap();
    }
    git(&forge, &["add", "a.txt", "b.txt"]);
    git(&forge, &["commit", "-q", "-m", "files"]);
    git(&forge, &["push", "-q", "origin", "main"]);
    git(&path, &["merge", "-q", "--ff-only", "main"]);
    // Edits git's status no longer shows.
    git(&path, &["update-index", "--assume-unchanged", "a.txt"]);
    std::fs::write(path.join("a.txt"), "hidden").unwrap();
    assert_eq!(git(&path, &["status", "--porcelain"]), "");
    assert_safety(
        &world,
        &root,
        &["dirty", "head-in-remote-branch"],
        &["dirty"],
    );
    git(&path, &["update-index", "--no-assume-unchanged", "a.txt"]);
    git(&path, &["checkout", "--", "a.txt"]);
    git(&path, &["update-index", "--skip-worktree", "b.txt"]);
    assert_safety(
        &world,
        &root,
        &["dirty", "head-in-remote-branch"],
        &["dirty"],
    );
}

#[test]
fn a_commit_in_no_remote_tracking_branch_blocks_until_it_is_pushed() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    git(&path, &["commit", "-q", "--allow-empty", "-m", "local"]);
    assert_safety(
        &world,
        &root,
        &["clean", "head-not-in-remote-branch"],
        &["head-not-in-remote-branch"],
    );
    // Pushing it under any name is enough, and nothing is fetched to find out.
    git(
        &path,
        &["push", "-q", "origin", "HEAD:refs/heads/elsewhere"],
    );
    assert_safety(&world, &root, &["clean", "head-in-remote-branch"], &[]);
}

#[test]
fn a_repository_with_no_remote_has_its_head_in_no_remote_tracking_branch() {
    let world = World::new();
    let root = world.workspace("solo");
    repository(&root.join("solo"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "solo", "solo"]).ok();
    person
        .run(&[
            "worktree", "create", "solo", "t1", "--branch", "b1", "--base", "main",
        ])
        .ok();
    assert_eq!(
        person.json(&["worktree", "info", "solo", "t1"])["worktree"]["safety"],
        assessed(
            &["clean", "head-not-in-remote-branch"],
            &["head-not-in-remote-branch"]
        )
    );
}

#[test]
fn an_unborn_head_has_unknown_containment() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    git(&path, &["checkout", "-q", "--orphan", "fresh"]);
    git(&path, &["rm", "-rq", "--cached", "--ignore-unmatch", "."]);
    assert_safety(
        &world,
        &root,
        &["clean", "head-containment-unknown"],
        &["head-containment-unknown"],
    );
}

#[test]
fn a_vanished_checkout_is_missing_and_removable() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    std::fs::remove_dir_all(&path).unwrap();
    assert_safety(&world, &root, &["checkout-missing"], &[]);
}

#[test]
fn a_checkout_that_is_no_linked_worktree_of_the_repository_has_invalid_git_metadata() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    let invalid = ["git-metadata-invalid"];
    // Its link to the Repository is gone.
    std::fs::rename(path.join(".git"), root.join("kept-dot-git")).unwrap();
    assert_safety(&world, &root, &invalid, &invalid);
    // A plain folder.
    std::fs::remove_dir_all(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_safety(&world, &root, &invalid, &invalid);
    // A clone of its own.
    std::fs::remove_dir(&path).unwrap();
    repository(&path);
    assert_safety(&world, &root, &invalid, &invalid);
    // A linked worktree of another repository.
    std::fs::remove_dir_all(&path).unwrap();
    let other = repository(&world.root().join("work/other"));
    git(
        &other,
        &["worktree", "add", "-q", path.to_str().unwrap(), "-b", "x"],
    );
    assert_safety(&world, &root, &invalid, &invalid);
}

#[test]
fn worktrees_of_a_project_whose_repository_is_missing_have_invalid_git_metadata() {
    let world = World::new();
    let (root, forge, _) = factory(&world);
    std::fs::rename(&forge, root.join("moved")).unwrap();
    let invalid = ["git-metadata-invalid"];
    assert_safety(&world, &root, &invalid, &invalid);
}

#[test]
fn a_link_in_the_layout_makes_the_placement_invalid() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    let moved = world.root().join("work/moved");
    std::fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    let misplaced = ["placement-invalid"];
    assert_safety(&world, &root, &misplaced, &misplaced);
    // A file, where only a folder can be.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, "not a folder").unwrap();
    assert_safety(&world, &root, &misplaced, &misplaced);
    // The Slug folder too.
    std::fs::remove_file(&path).unwrap();
    let slug = root.join(".forge-workspaces/forge");
    std::fs::rename(&slug, world.root().join("work/slug")).unwrap();
    std::os::unix::fs::symlink(world.root().join("work/slug"), &slug).unwrap();
    assert_safety(&world, &root, &misplaced, &misplaced);
}

/// Whether git still has a worktree registered at a path.
fn registered(repository: &Path, path: &Path) -> bool {
    git(repository, &["worktree", "list", "--porcelain"])
        .lines()
        .any(|line| line.strip_prefix("worktree ") == Some(path.to_str().unwrap()))
}

#[test]
fn a_clean_pushed_worktree_is_removed_without_force_and_its_branch_is_kept() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    let person = world.person().in_directory(&root);
    let removed = person.json(&["worktree", "remove", "forge", "t1"]);
    assert_eq!(
        removed,
        json!({
            "worktree": {
                "project": "factory/forge",
                "workspace": "factory",
                "slug": "forge",
                "id": "t1",
                "path": arg(&path),
                "state": "ready",
                "branch": "b1",
                "safety": assessed(&["clean", "head-in-remote-branch"], &[]),
            },
            "deleted_folder": true,
        })
    );
    assert!(!path.exists());
    assert!(!registered(&forge, &path));
    assert_eq!(git(&forge, &["branch", "--list", "b1"]), "b1");
    person
        .run(&["worktree", "info", "forge", "t1", "--json"])
        .refused_json(1, "unknown-worktree");
    assert_eq!(
        person.json(&["worktree", "list"]),
        json!({"workspace": "factory", "worktrees": []})
    );
}

#[test]
fn a_removed_worktree_id_can_be_created_again() {
    let world = World::new();
    let (root, _, path) = factory(&world);
    let person = world.person().in_directory(&root);
    assert_eq!(
        person.run(&["worktree", "remove", "forge", "t1"]).ok(),
        format!(
            "removed Managed Worktree factory/forge t1 at {}; its branch b1 is kept\n",
            arg(&path)
        )
    );
    let created = person.json(&["worktree", "create", "forge", "t1", "--branch", "b1"]);
    assert_eq!(created["created"], true);
    assert_eq!(created["worktree"]["branch"], "b1");
    assert!(path.join(".git").is_file());
}

/// Runs `remove` of `t1`, with `--force` if asked, from the Workspace Root.
fn remove(world: &World, root: &Path, force: bool) -> crate::support::Ran {
    let mut args = vec!["worktree", "remove", "forge", "t1", "--json"];
    if force {
        args.push("--force");
    }
    world.person().in_directory(root).run(&args)
}

/// Asserts that `remove` without `--force` is refused for these blockers and changed nothing.
#[track_caller]
fn assert_refused(world: &World, root: &Path, blockers: &str) {
    let message = remove(world, root, false).refused_json(1, "unsafe-removal");
    assert_eq!(
        message,
        format!(
            "the Managed Worktree factory/forge t1 could lose work if it were removed ({blockers}). Nothing was removed; --force removes it anyway, and keeps its branch."
        )
    );
    // Still there.
    world
        .person()
        .in_directory(root)
        .json(&["worktree", "info", "forge", "t1"]);
}

#[test]
fn remove_without_force_refuses_every_blocker() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    std::fs::write(path.join("work.txt"), "work").unwrap();
    assert_refused(&world, &root, "dirty");
    assert_eq!(
        std::fs::read_to_string(path.join("work.txt")).unwrap(),
        "work"
    );
    git(&path, &["add", "work.txt"]);
    git(&path, &["commit", "-q", "-m", "work"]);
    assert_refused(&world, &root, "head-not-in-remote-branch");
    std::fs::write(path.join("more.txt"), "more").unwrap();
    assert_refused(&world, &root, "dirty, head-not-in-remote-branch");
    std::fs::remove_file(path.join("more.txt")).unwrap();
    git(&path, &["checkout", "-q", "--orphan", "fresh"]);
    git(&path, &["rm", "-rq", "--cached", "."]);
    std::fs::remove_file(path.join("work.txt")).unwrap();
    assert_refused(&world, &root, "head-containment-unknown");
    std::fs::rename(path.join(".git"), root.join("kept-dot-git")).unwrap();
    assert_refused(&world, &root, "git-metadata-invalid");
    std::fs::rename(root.join("kept-dot-git"), path.join(".git")).unwrap();
    let moved = world.root().join("work/moved");
    std::fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    assert_refused(&world, &root, "placement-invalid");
    assert!(moved.join(".git").is_file());
    assert!(registered(&forge, &path));
    // The human form.
    let refused = world
        .person()
        .in_directory(&root)
        .run(&["worktree", "remove", "forge", "t1"])
        .refused(1, "unsafe-removal");
    assert!(
        refused.ends_with("\nhint: forge-workspaces worktree info factory/forge t1\n"),
        "{refused}"
    );
}

#[test]
fn a_missing_checkout_is_removed_without_force_with_gits_registration() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    std::fs::remove_dir_all(&path).unwrap();
    assert!(registered(&forge, &path));
    let removed: Value = serde_json::from_str(&remove(&world, &root, false).ok()).unwrap();
    assert_eq!(removed["deleted_folder"], false);
    assert_eq!(
        removed["worktree"]["safety"],
        assessed(&["checkout-missing"], &[])
    );
    assert!(!registered(&forge, &path));
    assert_eq!(git(&forge, &["branch", "--list", "b1"]), "b1");
    world
        .person()
        .in_directory(&root)
        .run(&["worktree", "create", "forge", "t1", "--branch", "b1"])
        .ok();
}

#[test]
fn force_removes_a_dirty_unpushed_worktree_and_keeps_its_branch() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    git(&path, &["commit", "-q", "--allow-empty", "-m", "local"]);
    let local = git(&path, &["rev-parse", "HEAD"]);
    std::fs::write(path.join("work.txt"), "work").unwrap();
    std::fs::create_dir(path.join("deep")).unwrap();
    std::fs::write(path.join("deep/more.txt"), "more").unwrap();
    let removed: Value = serde_json::from_str(&remove(&world, &root, true).ok()).unwrap();
    assert_eq!(removed["deleted_folder"], true);
    assert_eq!(
        removed["worktree"]["safety"]["blockers"],
        json!(["dirty", "head-not-in-remote-branch"])
    );
    assert!(!path.exists());
    assert!(!registered(&forge, &path));
    // The branch, and its unpushed commit with it.
    assert_eq!(git(&forge, &["rev-parse", "b1"]), local);
}

#[test]
fn force_never_removes_a_locked_worktree() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    git(
        &forge,
        &[
            "worktree",
            "lock",
            "--reason",
            "mine",
            path.to_str().unwrap(),
        ],
    );
    for force in [false, true] {
        let message = remove(&world, &root, force).refused_json(1, "worktree-locked");
        assert_eq!(
            message,
            format!(
                "git has the Managed Worktree factory/forge t1 at {0} locked, so it is not removed, even with --force. Unlock it with git -C {1} worktree unlock {0} first.",
                arg(&path),
                arg(&forge)
            )
        );
    }
    // Locked with its git metadata broken too.
    std::fs::rename(path.join(".git"), root.join("kept-dot-git")).unwrap();
    remove(&world, &root, true).refused_json(1, "worktree-locked");
    assert!(path.is_dir());
    assert!(registered(&forge, &path));
    world
        .person()
        .in_directory(&root)
        .json(&["worktree", "info", "forge", "t1"]);
}

#[test]
fn force_never_touches_a_path_outside_the_layout() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    let moved = world.root().join("work/moved");
    std::fs::rename(&path, &moved).unwrap();
    std::fs::write(moved.join("work.txt"), "work").unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    let removed: Value = serde_json::from_str(&remove(&world, &root, true).ok()).unwrap();
    assert_eq!(removed["deleted_folder"], false);
    assert_eq!(
        removed["worktree"]["safety"],
        assessed(&["placement-invalid"], &["placement-invalid"])
    );
    // The link, what it points to, and git's registration are all as they were.
    assert!(path.is_symlink());
    assert_eq!(
        std::fs::read_to_string(moved.join("work.txt")).unwrap(),
        "work"
    );
    assert!(registered(&forge, &path));
    world
        .person()
        .in_directory(&root)
        .run(&["worktree", "info", "forge", "t1", "--json"])
        .refused_json(1, "unknown-worktree");
    // A redirected Slug folder too.
    let person = world.person().in_directory(&root);
    std::fs::remove_file(&path).unwrap();
    person
        .run(&[
            "worktree", "create", "forge", "t2", "--branch", "b2", "--base", "main",
        ])
        .ok();
    let slug = root.join(".forge-workspaces/forge");
    let elsewhere = world.root().join("work/slug");
    std::fs::rename(&slug, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &slug).unwrap();
    assert_eq!(
        person
            .run(&["worktree", "remove", "forge", "t2", "--force"])
            .ok(),
        format!(
            "removed Managed Worktree factory/forge t2; nothing was deleted at {}\n",
            arg(&root.join(".forge-workspaces/forge/t2"))
        )
    );
    assert!(elsewhere.join("t2/.git").is_file());
}

#[test]
fn force_deletes_a_folder_with_broken_git_metadata_and_gits_registration_of_it() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    std::fs::rename(path.join(".git"), root.join("kept-dot-git")).unwrap();
    std::fs::write(path.join("left.txt"), "left").unwrap();
    assert!(registered(&forge, &path));
    let removed: Value = serde_json::from_str(&remove(&world, &root, true).ok()).unwrap();
    assert_eq!(removed["deleted_folder"], true);
    assert!(!path.exists());
    assert!(!registered(&forge, &path));
    assert_eq!(git(&forge, &["branch", "--list", "b1"]), "b1");
    // A clone of its own at the path, which git never registered, is deleted too.
    let person = world.person().in_directory(&root);
    person
        .run(&["worktree", "create", "forge", "t1", "--branch", "b1"])
        .ok();
    git(&forge, &["worktree", "remove", path.to_str().unwrap()]);
    repository(&path);
    remove(&world, &root, false).refused_json(1, "unsafe-removal");
    remove(&world, &root, true).ok();
    assert!(!path.exists());
}

#[test]
fn force_deletes_the_folder_of_a_project_whose_repository_is_missing() {
    let world = World::new();
    let (root, forge, path) = factory(&world);
    let moved = root.join("moved");
    std::fs::rename(&forge, &moved).unwrap();
    remove(&world, &root, false).refused_json(1, "unsafe-removal");
    let removed: Value = serde_json::from_str(&remove(&world, &root, true).ok()).unwrap();
    assert_eq!(removed["deleted_folder"], true);
    assert!(!path.exists());
    // The Repository elsewhere was not asked: its branch and its registration are left, for git
    // to prune.
    assert_eq!(
        git(
            &moved,
            &["branch", "--list", "--format=%(refname:short)", "b1"]
        ),
        "b1"
    );
}

#[test]
fn removing_an_unknown_worktree_is_refused() {
    let world = World::new();
    let (root, _, _) = factory(&world);
    let person = world.person().in_directory(&root);
    person
        .run(&["worktree", "remove", "forge", "t9", "--json"])
        .refused_json(1, "unknown-worktree");
    person
        .run(&["worktree", "remove", "nope", "t1", "--force", "--json"])
        .refused_json(1, "unknown-project");
}
