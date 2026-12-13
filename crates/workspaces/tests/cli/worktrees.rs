//! Managed Worktrees: creating them at their fixed path, and inspecting and listing them.
use crate::support::{World, arg, branch, git, repository};
use serde_json::json;
use std::path::{Path, PathBuf};

/// A Workspace `factory` with the Project `forge`, whose Repository has an `origin`.
fn factory(world: &World) -> (PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world.remote(&forge);
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "forge", "forge"])
        .ok();
    (root, forge)
}

fn worktree_path(root: &Path, project: &str, id: &str) -> PathBuf {
    root.join(".forge-workspaces").join(project).join(id)
}

#[test]
fn a_new_branch_from_a_base_makes_a_ready_linked_worktree_at_the_fixed_path() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let person = world.person().in_directory(&root);
    let created = person.json(&[
        "worktree",
        "create",
        "forge",
        "t1",
        "--branch",
        "feat/t1",
        "--base",
        "origin/main",
    ]);
    let path = worktree_path(&root, "forge", "t1");
    assert_eq!(
        created,
        json!({
            "worktree": {
                "project": "forge",
                "workspace": "factory",
                "id": "t1",
                "path": arg(&path),
                "state": "ready",
                "branch": "feat/t1",
                "safety": {
                    "facts": ["clean", "head-in-remote-branch"],
                    "blockers": [],
                    "removable": true,
                },
            },
            "created": true,
        })
    );
    assert_eq!(branch(&path), "feat/t1");
    // A linked worktree of the Project's Repository.
    let common = git(
        &path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    );
    assert_eq!(Path::new(&common), forge.join(".git"));
    assert_eq!(
        git(&path, &["rev-parse", "HEAD"]),
        git(&forge, &["rev-parse", "origin/main"])
    );
}

#[test]
fn an_existing_branch_is_checked_out_as_it_is() {
    let world = World::new();
    let (root, forge) = factory(&world);
    git(&forge, &["branch", "old", "HEAD"]);
    git(&forge, &["commit", "-q", "--allow-empty", "-m", "second"]);
    let created = world
        .person()
        .in_directory(&forge)
        .run(&["worktree", "create", "forge", "t2", "--branch", "old"]);
    assert_eq!(
        created.ok(),
        format!(
            "created Managed Worktree forge t2 at {} on branch old\n",
            arg(&worktree_path(&root, "forge", "t2"))
        )
    );
    let path = worktree_path(&root, "forge", "t2");
    assert_eq!(branch(&path), "old");
    assert_eq!(
        git(&path, &["rev-parse", "HEAD"]),
        git(&forge, &["rev-parse", "HEAD~1"])
    );
}

#[test]
fn create_refuses_what_breaks_the_branch_base_and_id_rules() {
    let world = World::new();
    let (root, forge) = factory(&world);
    git(&forge, &["branch", "old", "HEAD"]);
    let person = world.person().in_directory(&root);
    let create = |args: &[&str]| person.run(&[&["worktree", "create", "forge"], args].concat());
    // No branch at all: there is no default.
    let usage = create(&["t1"]).refused(2, "usage");
    assert!(usage.contains("--branch"), "{usage}");
    assert_eq!(
        create(&["t1", "--branch", "old", "--base", "main", "--json"])
            .refused_json(1, "branch-exists"),
        "the branch old exists and is checked out as it is, so --base cannot be given. Leave out --base."
    );
    assert_eq!(
        create(&["t1", "--branch", "new", "--json"]).refused_json(1, "base-required"),
        "the branch new does not exist, so --base must say what it starts from."
    );
    for bad in ["_t1", "t.1", "", &"t".repeat(65)] {
        create(&[bad, "--branch", "new", "--base", "main", "--json"]).refused_json(1, "invalid-id");
    }
    create(&["t1", "--branch", "no..dots", "--base", "main", "--json"])
        .refused_json(1, "invalid-branch");
    // Neither is ever read as an option, even when clap lets it through.
    create(&["t1", "--branch=-x", "--base", "main", "--json"]).refused_json(1, "invalid-branch");
    create(&["t1", "--branch", "x", "--base=-main", "--json"]).refused_json(1, "invalid-base");
    // Nothing was made, and no branch.
    assert!(!root.join(".forge-workspaces/forge/t1").exists());
    assert_eq!(git(&forge, &["branch", "--list", "new", "x"]), "");
    assert_eq!(
        person.json(&["worktree", "list"]),
        json!({"workspace": "factory", "worktrees": []})
    );
}

#[test]
fn create_is_refused_for_a_project_whose_repository_is_missing() {
    let world = World::new();
    let (root, forge) = factory(&world);
    std::fs::rename(&forge, root.join("elsewhere")).unwrap();
    let message = world
        .person()
        .in_directory(&root)
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b", "--base", "main", "--json",
        ])
        .refused_json(1, "repository-missing");
    assert_eq!(
        message,
        format!(
            "the Repository of the Project forge is missing from {}, so no Managed Worktree can be made from it.",
            arg(&forge)
        )
    );
    assert!(!root.join(".forge-workspaces").exists());
}

#[test]
fn a_failed_git_step_surfaces_gits_own_text() {
    let world = World::new();
    let (root, _) = factory(&world);
    let person = world.person().in_directory(&root);
    let message = person
        .run(&[
            "worktree",
            "create",
            "forge",
            "t1",
            "--branch",
            "b",
            "--base",
            "no-such-commit",
            "--json",
        ])
        .refused_json(1, "git-failed");
    assert!(
        message.starts_with("git could not make the Managed Worktree forge t1. git said: "),
        "{message}"
    );
    assert!(message.contains("no-such-commit"), "{message}");
    assert_eq!(
        person.json(&["worktree", "info", "forge", "t1"])["worktree"]["state"],
        "cleanup-required"
    );
}

#[test]
fn rerunning_create_returns_a_ready_worktree_unchanged_unless_the_branch_differs() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let person = world.person().in_directory(&root);
    let first = person.json(&[
        "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
    ]);
    let path = worktree_path(&root, "forge", "t1");
    std::fs::write(path.join("work.txt"), "kept").unwrap();
    let again = person.json(&["worktree", "create", "forge", "t1", "--branch", "b1"]);
    let mut unchanged = first["worktree"].clone();
    // Only its safety reflects the new file.
    unchanged["safety"] = json!({
        "facts": ["dirty", "head-in-remote-branch"],
        "blockers": ["dirty"],
        "removable": false,
    });
    assert_eq!(again["worktree"], unchanged);
    assert_eq!(again["created"], false);
    assert_eq!(
        person
            .run(&["worktree", "create", "forge", "t1", "--branch", "b1"])
            .ok(),
        format!(
            "Managed Worktree forge t1 already exists at {} on branch b1\n",
            arg(&path)
        )
    );
    assert_eq!(
        std::fs::read_to_string(path.join("work.txt")).unwrap(),
        "kept"
    );
    assert_eq!(
        person
            .run(&[
                "worktree", "create", "forge", "t1", "--branch", "b2", "--base", "main", "--json"
            ])
            .refused_json(1, "branch-mismatch"),
        "the Managed Worktree forge t1 has the branch b1 at its HEAD, not b2."
    );
    // The branch exists, so --base is refused even on a rerun.
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main", "--json",
        ])
        .refused_json(1, "branch-exists");
    assert_eq!(git(&forge, &["branch", "--list", "b2"]), "");
}

#[test]
fn the_worktree_root_ignores_itself_in_a_single_repository_workspace() {
    let world = World::new();
    let root = world.workspace("single");
    repository(&root);
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "single", "."]).ok();
    person
        .run(&[
            "worktree", "create", "single", "t1", "--branch", "b1", "--base", "main",
        ])
        .ok();
    let gitignore = root.join(".forge-workspaces/.gitignore");
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n");
    assert_eq!(
        git(&root, &["status", "--porcelain", "--untracked-files=all"]),
        ""
    );
    // A deleted one comes back with the next create, a rerun included.
    std::fs::remove_file(&gitignore).unwrap();
    assert_ne!(
        git(&root, &["status", "--porcelain", "--untracked-files=all"]),
        ""
    );
    person
        .run(&["worktree", "create", "single", "t1", "--branch", "b1"])
        .ok();
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n");
    assert_eq!(
        git(&root, &["status", "--porcelain", "--untracked-files=all"]),
        ""
    );
    // One that was changed is left as it is.
    std::fs::write(&gitignore, "*\n# mine\n").unwrap();
    person
        .run(&[
            "worktree", "create", "single", "t2", "--branch", "b2", "--base", "main",
        ])
        .ok();
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n# mine\n");
}

#[test]
fn links_in_the_layout_are_refused_before_git_runs_dangling_ones_too() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let elsewhere = world.root().join("work/elsewhere");
    std::fs::create_dir_all(elsewhere.join("forge")).unwrap();
    let layout = root.join(".forge-workspaces");
    let cases: [(PathBuf, PathBuf); 6] = [
        (layout.clone(), elsewhere.clone()),
        (layout.clone(), world.root().join("work/nothing")),
        (layout.join("forge"), elsewhere.join("forge")),
        (layout.join("forge"), world.root().join("work/nothing")),
        (layout.join("forge/t1"), elsewhere.join("forge")),
        (layout.join("forge/t1"), world.root().join("work/nothing")),
    ];
    for (link, target) in cases {
        let _ = std::fs::remove_dir_all(&layout);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let message = world
            .person()
            .in_directory(&root)
            .run(&[
                "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main", "--json",
            ])
            .refused_json(1, "placement-invalid");
        assert_eq!(
            message,
            format!(
                "{} is a symbolic link. Managed Worktrees are only made, kept and removed at their fixed path, never through a link.",
                arg(&link)
            )
        );
        // git never ran: no branch, nothing made through the link.
        assert_eq!(git(&forge, &["branch", "--list", "b1"]), "");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1);
        assert_eq!(
            std::fs::read_dir(elsewhere.join("forge")).unwrap().count(),
            0
        );
        assert!(!world.root().join("work/nothing").exists());
        std::fs::remove_file(&link).unwrap();
    }
}

#[test]
fn something_already_at_the_fixed_path_is_never_taken_over() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let path = worktree_path(&root, "forge", "t1");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("notes.txt"), "mine").unwrap();
    world
        .person()
        .in_directory(&root)
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main", "--json",
        ])
        .refused_json(1, "worktree-path-occupied");
    assert_eq!(
        std::fs::read_to_string(path.join("notes.txt")).unwrap(),
        "mine"
    );
    assert_eq!(git(&forge, &["branch", "--list", "b1"]), "");
}

#[test]
fn parallel_creates_of_different_worktree_ids_on_one_repository_all_succeed() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let ids: Vec<String> = (0..8).map(|n| format!("t{n}")).collect();
    let children: Vec<_> = ids
        .iter()
        .map(|id| {
            world
                .person()
                .in_directory(&root)
                .command(&[
                    "worktree", "create", "forge", id, "--branch", id, "--base", "main", "--json",
                ])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in children {
        let ran = crate::support::Ran::from(child.wait_with_output().unwrap());
        let created: serde_json::Value = serde_json::from_str(&ran.ok()).unwrap();
        assert_eq!(created["worktree"]["state"], "ready");
    }
    for id in &ids {
        assert_eq!(branch(&worktree_path(&root, "forge", id)), *id);
    }
    let listed = world
        .person()
        .in_directory(&root)
        .json(&["worktree", "list"]);
    assert_eq!(listed["worktrees"].as_array().unwrap().len(), ids.len());
    assert_eq!(
        git(&forge, &["worktree", "list", "--porcelain"])
            .lines()
            .filter(|line| line.starts_with("worktree "))
            .count(),
        ids.len() + 1
    );
}

/// The safety of a clean Managed Worktree, by whether its HEAD was pushed.
fn pushed_or_not(pushed: bool) -> serde_json::Value {
    if pushed {
        json!({"facts": ["clean", "head-in-remote-branch"], "blockers": [], "removable": true})
    } else {
        json!({
            "facts": ["clean", "head-not-in-remote-branch"],
            "blockers": ["head-not-in-remote-branch"],
            "removable": false,
        })
    }
}

#[test]
fn a_workspace_without_managed_worktrees_says_how_to_create_one_from_any_folder() {
    let world = World::new();
    let root = world.workspace("factory");
    for said in [
        world
            .person()
            .in_directory(&root)
            .run(&["worktree", "list"])
            .ok(),
        world
            .person()
            .run(&["worktree", "list", "--workspace", "factory"])
            .ok(),
    ] {
        assert_eq!(
            said,
            "Workspace factory has no Managed Worktrees here. Create one with forge-workspaces \
             worktree create <project-id> <worktree-id> --branch <branch> --workspace factory.\n"
        );
    }
}

#[test]
fn info_and_list_read_the_branch_live_and_list_filters_by_project() {
    let world = World::new();
    let (root, _) = factory(&world);
    repository(&root.join("tools"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "tools", "tools"]).ok();
    for (project, id) in [("forge", "t1"), ("forge", "t2"), ("tools", "t1")] {
        person
            .run(&[
                "worktree",
                "create",
                project,
                id,
                "--branch",
                &format!("{project}-{id}"),
                "--base",
                "main",
            ])
            .ok();
    }
    let t1 = worktree_path(&root, "forge", "t1");
    // Changed by hand, behind forge-workspaces' back.
    git(&t1, &["switch", "-q", "-c", "by-hand"]);
    git(
        &worktree_path(&root, "forge", "t2"),
        &["switch", "-q", "--detach"],
    );
    let entry = |project: &str, id: &str, branch: Option<&str>| {
        json!({
            "project": project,
            "workspace": "factory",
            "id": id,
            "path": arg(&worktree_path(&root, project, id)),
            "state": "ready",
            "branch": branch,
            "safety": pushed_or_not(project == "forge"),
        })
    };
    assert_eq!(
        person.json(&["worktree", "info", "forge", "t1"]),
        json!({"worktree": entry("forge", "t1", Some("by-hand"))})
    );
    assert_eq!(
        person.run(&["worktree", "info", "forge", "t2"]).ok(),
        format!(
            "project      forge\n\
             workspace    factory\n\
             worktree id  t2\n\
             path         {}\n\
             state        ready\n\
             branch       (none)\n\
             safety       clean, head-in-remote-branch: removable\n",
            arg(&worktree_path(&root, "forge", "t2"))
        )
    );
    assert_eq!(
        person.json(&["worktree", "list"]),
        json!({"workspace": "factory", "worktrees": [
            entry("forge", "t1", Some("by-hand")),
            entry("forge", "t2", None),
            entry("tools", "t1", Some("tools-t1")),
        ]})
    );
    assert_eq!(
        person.json(&["worktree", "list", "--project", "tools"]),
        json!({"workspace": "factory", "worktrees": [entry("tools", "t1", Some("tools-t1"))]})
    );
    // From outside every root, with a Project Id or --workspace.
    let outside = world.person();
    assert_eq!(
        outside.json(&["worktree", "list", "--project", "tools"])["worktrees"],
        json!([entry("tools", "t1", Some("tools-t1"))])
    );
    assert_eq!(
        outside.json(&["worktree", "list", "--workspace", "factory"])["worktrees"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let listed = person.run(&["worktree", "list"]).ok();
    assert_eq!(
        listed
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["PROJECT", "WORKTREE", "STATE", "BRANCH", "SAFETY", "PATH"]
    );
    assert!(
        listed.contains("forge    t2        ready  (none)"),
        "{listed}"
    );
    // The real count of each Project's Managed Worktrees.
    assert_eq!(
        person.json(&["project", "info", "forge"])["managed_worktrees"],
        2
    );
    assert_eq!(
        person.json(&["project", "info", "tools"])["managed_worktrees"],
        1
    );
}

#[test]
fn info_of_a_worktree_id_the_project_lacks_is_refused() {
    let world = World::new();
    let (root, _) = factory(&world);
    let person = world.person().in_directory(&root);
    assert_eq!(
        person
            .run(&["worktree", "info", "forge", "t9"])
            .refused(1, "unknown-worktree"),
        "the Project forge has no Managed Worktree t9.\n\
         hint: forge-workspaces worktree list --project forge --workspace factory\n"
    );
    person
        .run(&["worktree", "info", "nope", "t9", "--json"])
        .refused_json(1, "unknown-project");
    assert_eq!(
        person.json(&["worktree", "list"]),
        json!({"workspace": "factory", "worktrees": []})
    );
}
