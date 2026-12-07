//! `worktree recover`: registering again a linked worktree made by hand at the fixed path, or one
//! lost from the store.
use crate::support::{World, arg, git, repository};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

/// A Workspace `factory` with the Project `forge`, whose Repository has an `origin` and the
/// branch `old`.
fn factory(world: &World, hook: Option<&str>) -> (PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world.remote(&forge);
    git(&forge, &["branch", "old", "HEAD"]);
    let mut args = vec!["project", "add", "forge", "forge"];
    if let Some(hook) = hook {
        args.extend(["--setup-hook", hook]);
    }
    world.person().in_directory(&root).run(&args).ok();
    (root, forge)
}

fn worktree_path(root: &Path, id: &str) -> PathBuf {
    root.join(".forge-workspaces/forge").join(id)
}

/// A linked worktree of a repository at a path, made with git by hand on a new branch.
fn by_hand(repository: &Path, path: &Path, branch: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    git(
        repository,
        &["worktree", "add", "-q", "-b", branch, arg(path), "HEAD"],
    );
}

/// The parts of a shown Managed Worktree that recover settles; a later field, such as its safety,
/// is left out.
fn settled(worktree: &Value) -> Value {
    let keys = [
        "project",
        "workspace",
        "slug",
        "id",
        "path",
        "state",
        "branch",
    ];
    keys.iter()
        .map(|key| ((*key).to_owned(), worktree[*key].clone()))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn a_linked_worktree_made_by_hand_at_the_fixed_path_is_adopted_ready_on_its_branch() {
    let world = World::new();
    let out = world.root().join("hook-ran");
    let (root, forge) = factory(&world, Some(&format!(": > '{}'", arg(&out))));
    let path = worktree_path(&root, "t1");
    by_hand(&forge, &path, "feat/by-hand");
    let person = world.person().in_directory(&root);
    let expected = json!({
        "project": "factory/forge",
        "workspace": "factory",
        "slug": "forge",
        "id": "t1",
        "path": arg(&path),
        "state": "ready",
        "branch": "feat/by-hand",
    });
    let recovered = person.json(&["worktree", "recover", "forge", "t1"]);
    assert_eq!(recovered.as_object().unwrap().len(), 1, "{recovered}");
    assert_eq!(settled(&recovered["worktree"]), expected);
    // Without --run-hook, the Project's Setup Hook never ran.
    assert!(!out.exists());
    let shown = person.json(&["worktree", "info", "forge", "t1"]);
    assert_eq!(settled(&shown["worktree"]), expected);
    // Its checkout is untouched.
    assert_eq!(
        git(&path, &["symbolic-ref", "--short", "HEAD"]),
        "feat/by-hand"
    );
}

#[test]
fn run_hook_adopts_it_and_runs_the_setup_hook_with_its_variables_until_it_is_ready() {
    let world = World::new();
    let out = world.root().join("hook");
    let names = [
        "FORGE_WORKSPACES_WORKSPACE",
        "FORGE_WORKSPACES_PROJECT",
        "FORGE_WORKSPACES_SLUG",
        "FORGE_WORKSPACES_WORKTREE_ID",
        "FORGE_WORKSPACES_WORKTREE_PATH",
        "FORGE_WORKSPACES_REPOSITORY_PATH",
        "FORGE_WORKSPACES_BRANCH",
        "FORGE_WORKSPACES_BASE",
        "CALLER_ONLY",
    ];
    let mut hook = format!("out='{}'; pwd > \"$out.cwd\"; : > \"$out.vars\"", arg(&out));
    for name in names {
        write!(
            hook,
            "; printf '%s=%s\\n' {name} \"${{{name}-unset}}\" >> \"$out.vars\""
        )
        .unwrap();
    }
    let (root, forge) = factory(&world, Some(&hook));
    let path = worktree_path(&root, "t1");
    by_hand(&forge, &path, "feat/by-hand");
    let person = world
        .person()
        .in_directory(&root)
        .env("CALLER_ONLY", "from the caller");
    let (stdout, _) = person
        .run(&["worktree", "recover", "forge", "t1", "--run-hook", "--json"])
        .succeeded();
    let recovered: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(recovered["worktree"]["state"], "ready");
    assert_eq!(recovered["worktree"]["branch"], "feat/by-hand");
    let read = |suffix: &str| std::fs::read_to_string(format!("{}{suffix}", arg(&out))).unwrap();
    assert_eq!(read(".cwd"), format!("{}\n", arg(&path)));
    let expected: String = [
        ("FORGE_WORKSPACES_WORKSPACE", "factory"),
        ("FORGE_WORKSPACES_PROJECT", "factory/forge"),
        ("FORGE_WORKSPACES_SLUG", "forge"),
        ("FORGE_WORKSPACES_WORKTREE_ID", "t1"),
        ("FORGE_WORKSPACES_WORKTREE_PATH", arg(&path)),
        ("FORGE_WORKSPACES_REPOSITORY_PATH", arg(&forge)),
        ("FORGE_WORKSPACES_BRANCH", "feat/by-hand"),
        ("FORGE_WORKSPACES_BASE", ""),
        ("CALLER_ONLY", "from the caller"),
    ]
    .iter()
    .fold(String::new(), |mut lines, (name, value)| {
        writeln!(lines, "{name}={value}").unwrap();
        lines
    });
    assert_eq!(read(".vars"), expected);
    assert_eq!(
        person.json(&["worktree", "info", "forge", "t1"])["worktree"]["state"],
        "ready"
    );
}

#[test]
fn a_failing_hook_leaves_a_recovered_worktree_hook_pending_for_create_to_retry() {
    let world = World::new();
    let (root, forge) = factory(&world, Some("echo setting up; exit 3"));
    by_hand(&forge, &worktree_path(&root, "t1"), "feat/by-hand");
    let person = world.person().in_directory(&root);
    let ran = person.run(&["worktree", "recover", "forge", "t1", "--run-hook"]);
    assert_eq!(
        ran.failed(1),
        "setting up\n\
         forge-workspaces: setup-hook-failed: the Setup Hook of the Project factory/forge failed in the Managed Worktree t1 (exit status: 3). It stays hook-pending; fix the hook and run create again.\n\
         hint: forge-workspaces worktree create factory/forge t1 --branch feat/by-hand\n"
    );
    let state = |person: &crate::support::Caller| {
        person.json(&["worktree", "info", "forge", "t1"])["worktree"]["state"].clone()
    };
    assert_eq!(state(&person), "hook-pending");
    person
        .run(&["project", "edit", "forge", "--setup-hook", "echo fixed"])
        .ok();
    let (_, stderr) = person
        .run(&[
            "worktree",
            "create",
            "forge",
            "t1",
            "--branch",
            "feat/by-hand",
        ])
        .succeeded();
    assert_eq!(stderr, "fixed\n");
    assert_eq!(state(&person), "ready");
}

#[test]
fn run_hook_for_a_project_without_a_hook_adopts_it_ready() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    by_hand(&forge, &worktree_path(&root, "t1"), "feat/by-hand");
    let recovered = world.person().in_directory(&root).json(&[
        "worktree",
        "recover",
        "forge",
        "t1",
        "--run-hook",
    ]);
    assert_eq!(recovered["worktree"]["state"], "ready");
}

/// A hook run on a detached HEAD would leave the worktree `hook-pending` with no branch that a
/// `create` rerun could name, so `--run-hook` is refused there before anything is registered.
#[test]
fn run_hook_on_a_detached_head_is_refused_and_plain_recover_adopts_it_ready() {
    let world = World::new();
    let out = world.root().join("hook-ran");
    let (root, forge) = factory(&world, Some(&format!(": > '{}'", arg(&out))));
    let path = worktree_path(&root, "t1");
    by_hand(&forge, &path, "feat/by-hand");
    git(&path, &["switch", "-q", "--detach"]);
    let person = world.person().in_directory(&root);
    let ran = person.run(&["worktree", "recover", "forge", "t1", "--run-hook"]);
    assert_eq!(
        ran.refused(1, "detached-head"),
        format!(
            "the worktree at {} has a detached HEAD, so its Setup Hook cannot run with a branch that create could repeat. Check out a branch in it first, or recover it without --run-hook.\n",
            arg(&path)
        )
    );
    person
        .run(&["worktree", "recover", "forge", "t1", "--run-hook", "--json"])
        .refused_json(1, "detached-head");
    person
        .run(&["worktree", "info", "forge", "t1", "--json"])
        .refused_json(1, "unknown-worktree");
    assert!(!out.exists(), "the Setup Hook ran");
    let recovered = person.json(&["worktree", "recover", "forge", "t1"]);
    assert_eq!(recovered["worktree"]["state"], "ready");
    assert_eq!(recovered["worktree"]["branch"], Value::Null);
    assert!(!out.exists(), "the Setup Hook ran");
}

/// Asserts that recovering `t1` is refused with this word, and that nothing was registered.
#[track_caller]
fn refused(world: &World, root: &Path, failure_word: &str) -> String {
    let person = world.person().in_directory(root);
    let message = person
        .run(&["worktree", "recover", "forge", "t1", "--json"])
        .refused_json(1, failure_word);
    person
        .run(&["worktree", "info", "forge", "t1", "--json"])
        .refused_json(1, "unknown-worktree");
    message
}

#[test]
fn a_worktree_the_store_already_has_is_not_recovered_again() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    let person = world.person().in_directory(&root);
    person
        .run(&["worktree", "create", "forge", "t1", "--branch", "old"])
        .ok();
    let ran = person.run(&["worktree", "recover", "forge", "t1"]);
    assert_eq!(
        ran.failed(1),
        "forge-workspaces: worktree-exists: the Project factory/forge already has the Managed Worktree t1, ready, so it is not recovered again.\n\
         hint: forge-workspaces worktree info factory/forge t1\n"
    );
    // A recovered one, too.
    by_hand(&forge, &worktree_path(&root, "t2"), "feat/t2");
    person.run(&["worktree", "recover", "forge", "t2"]).ok();
    person
        .run(&["worktree", "recover", "forge", "t2", "--json"])
        .refused_json(1, "worktree-exists");
    assert_eq!(branch_at(&worktree_path(&root, "t1")), "old");
}

fn branch_at(path: &Path) -> String {
    git(path, &["symbolic-ref", "--short", "HEAD"])
}

#[test]
fn nothing_at_the_fixed_path_is_refused() {
    let world = World::new();
    let (root, _) = factory(&world, None);
    let message = refused(&world, &root, "path-missing");
    assert_eq!(
        message,
        format!(
            "nothing is at {}, so there is no worktree to adopt.",
            arg(&worktree_path(&root, "t1"))
        )
    );
    // Recover made no layout.
    assert!(!root.join(".forge-workspaces").exists());
}

#[test]
fn a_plain_or_empty_directory_at_the_fixed_path_is_refused_and_kept() {
    let world = World::new();
    let (root, _) = factory(&world, None);
    let path = worktree_path(&root, "t1");
    std::fs::create_dir_all(&path).unwrap();
    refused(&world, &root, "not-a-repository");
    std::fs::write(path.join("notes.txt"), "mine").unwrap();
    refused(&world, &root, "not-a-repository");
    assert_eq!(
        std::fs::read_to_string(path.join("notes.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn a_worktree_of_another_repository_or_a_repository_of_its_own_is_refused() {
    let world = World::new();
    let (root, _) = factory(&world, None);
    let path = worktree_path(&root, "t1");
    let other = repository(&world.root().join("other"));
    by_hand(&other, &path, "feat/other");
    let message = refused(&world, &root, "not-a-linked-worktree");
    assert_eq!(
        message,
        format!(
            "{} is a linked worktree of the repository at {}, not a linked worktree of the Project's Repository.",
            arg(&path),
            arg(&other.join(".git"))
        )
    );
    git(&other, &["worktree", "remove", arg(&path)]);
    repository(&path);
    refused(&world, &root, "not-a-linked-worktree");
}

#[test]
fn a_worktree_the_repository_has_registered_elsewhere_is_refused() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    let elsewhere = world.root().join("elsewhere");
    by_hand(&forge, &elsewhere, "feat/moved");
    // Moved by hand, so git still has it at its old path.
    let path = worktree_path(&root, "t1");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::rename(&elsewhere, &path).unwrap();
    let ran = world
        .person()
        .in_directory(&root)
        .run(&["worktree", "recover", "forge", "t1"]);
    assert_eq!(
        ran.refused(1, "not-a-linked-worktree"),
        format!(
            "{} is a worktree the Repository has no registration of, as if it was moved there by hand, not a linked worktree of the Project's Repository.\n\
             hint: git -C {} worktree repair\n",
            arg(&path),
            arg(&path)
        )
    );
    // After the repair git suggests, it is adopted.
    git(&path, &["worktree", "repair"]);
    world
        .person()
        .in_directory(&root)
        .run(&["worktree", "recover", "forge", "t1"])
        .ok();
}

#[test]
fn a_worktree_reached_through_a_link_is_refused() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    let elsewhere = world.root().join("elsewhere");
    by_hand(&forge, &elsewhere.join("t1"), "feat/linked");
    let slug_folder = root.join(".forge-workspaces/forge");
    std::fs::create_dir_all(&slug_folder).unwrap();
    // The worktree path itself, the Slug folder, and a dangling link.
    std::os::unix::fs::symlink(elsewhere.join("t1"), slug_folder.join("t1")).unwrap();
    refused(&world, &root, "placement-invalid");
    std::fs::remove_file(slug_folder.join("t1")).unwrap();
    std::fs::remove_dir(&slug_folder).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &slug_folder).unwrap();
    refused(&world, &root, "placement-invalid");
    std::fs::remove_file(&slug_folder).unwrap();
    std::fs::create_dir(&slug_folder).unwrap();
    std::os::unix::fs::symlink(world.root().join("gone"), slug_folder.join("t1")).unwrap();
    refused(&world, &root, "placement-invalid");
    assert_eq!(branch_at(&elsewhere.join("t1")), "feat/linked");
}

#[test]
fn a_workspace_root_that_now_resolves_elsewhere_is_out_of_the_layout() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    by_hand(&forge, &worktree_path(&root, "t1"), "feat/by-hand");
    // The root moves, and a link takes its place.
    let moved = world.root().join("moved");
    std::fs::rename(&root, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &root).unwrap();
    let message = world
        .person()
        .run(&["worktree", "recover", "factory/forge", "t1", "--json"])
        .refused_json(1, "placement-invalid");
    assert!(
        message.contains("no longer resolves to itself"),
        "{message}"
    );
}

#[test]
fn a_project_whose_repository_is_missing_recovers_nothing() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    by_hand(&forge, &worktree_path(&root, "t1"), "feat/by-hand");
    std::fs::rename(&forge, world.root().join("forge-gone")).unwrap();
    refused(&world, &root, "repository-missing");
}

#[test]
fn create_points_at_recover_for_a_worktree_made_by_hand_which_recover_then_adopts() {
    let world = World::new();
    let (root, forge) = factory(&world, None);
    let path = worktree_path(&root, "t1");
    by_hand(&forge, &path, "feat/by-hand");
    let person = world.person().in_directory(&root);
    let ran = person.run(&[
        "worktree",
        "create",
        "forge",
        "t1",
        "--branch",
        "feat/by-hand",
    ]);
    assert_eq!(
        ran.refused(1, "worktree-path-occupied"),
        format!(
            "{} already holds something, and the Project factory/forge has no Managed Worktree t1 there.\n\
             hint: forge-workspaces worktree recover factory/forge t1\n",
            arg(&path)
        )
    );
    person.run(&["worktree", "recover", "forge", "t1"]).ok();
    // Now create finds it, as made by an earlier attempt.
    let created = person.json(&[
        "worktree",
        "create",
        "forge",
        "t1",
        "--branch",
        "feat/by-hand",
    ]);
    assert_eq!(created["created"], false);
    assert_eq!(created["worktree"]["state"], "ready");
}
