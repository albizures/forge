//! Re-pointing and removing Workspaces and Projects, never while a Managed Worktree exists.
use crate::support::{World, arg, repository};
use serde_json::json;
use std::{fs, path::PathBuf};

/// A Workspace `factory` with the Projects `forge` at `forge` and `engine` at `libs/engine`.
fn factory(world: &World) -> PathBuf {
    let root = world.workspace("factory");
    repository(&root.join("forge"));
    repository(&root.join("libs/engine"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();
    person
        .run(&["project", "add", "engine", "libs/engine"])
        .ok();
    root
}

#[test]
fn a_workspace_moves_with_its_tree_and_its_projects_follow() {
    let world = World::new();
    let old = factory(&world);
    let new = world.root().join("roots/moved");
    fs::rename(&old, &new).unwrap();

    let moved = world
        .person()
        .json(&["workspace", "move", "factory", arg(&new)]);
    assert_eq!(
        moved,
        json!({"workspace": {"id": "factory", "root": arg(&new)}, "moved": true})
    );
    assert_eq!(
        world
            .person()
            .in_directory(new.join("libs/engine"))
            .json(&["here"]),
        json!({
            "workspace": {"id": "factory", "root": arg(&new)},
            "project": {
                "reference": "factory/engine",
                "repository": "libs/engine",
                "repository_path": arg(&new.join("libs/engine")),
            },
        })
    );
    let info = world.person().json(&["project", "info", "factory/forge"]);
    assert_eq!(info["project"]["repository_path"], arg(&new.join("forge")));
    assert_eq!(info["project"]["facts"], json!([]));
    // Sending it again, as a client does whose answer was lost, changes nothing.
    assert_eq!(
        world
            .person()
            .run(&["workspace", "move", "factory", arg(&new)])
            .ok(),
        format!("Workspace factory was already at {}\n", arg(&new))
    );
}

#[test]
fn a_workspace_move_is_refused_when_a_repository_is_missing_at_the_new_root() {
    let world = World::new();
    let old = factory(&world);
    let new = world.new_root("copy");
    repository(&new.join("forge"));
    // `libs/engine` is there, but holds no repository.
    fs::create_dir_all(new.join("libs/engine")).unwrap();
    let person = world.person();
    let message = person
        .run(&["workspace", "move", "factory", arg(&new), "--json"])
        .refused_json(1, "not-a-repository");
    assert!(message.contains("factory/engine"), "{message}");
    fs::remove_dir(new.join("libs/engine")).unwrap();
    let message = person
        .run(&["workspace", "move", "factory", arg(&new)])
        .refused(1, "path-missing");
    assert!(message.contains("factory/engine"), "{message}");
    // Nothing moved.
    assert_eq!(
        person.json(&["workspace", "list"]),
        json!({"workspaces": [{"id": "factory", "root": arg(&old)}]})
    );
}

#[test]
fn a_workspace_move_to_a_root_failing_the_root_rules_is_refused() {
    let world = World::new();
    let old = factory(&world);
    let other = world.workspace("other");
    let person = world.person();
    let refused = |root: &std::path::Path, word: &str| {
        person
            .run(&["workspace", "move", "factory", arg(root)])
            .refused(1, word);
    };
    refused(&world.root().join("roots/nowhere"), "root-missing");
    fs::write(world.root().join("roots/file"), "").unwrap();
    refused(&world.root().join("roots/file"), "root-not-directory");
    refused(&other, "root-overlap");
    refused(&other.join("inside"), "root-missing");
    fs::create_dir(other.join("inside")).unwrap();
    refused(&other.join("inside"), "root-overlap");
    refused(&world.root().join("roots"), "root-overlap");
    let worktree_root = old.join(".forge-workspaces/forge");
    fs::create_dir_all(&worktree_root).unwrap();
    refused(&worktree_root, "root-in-worktree-root");
    person
        .run(&["workspace", "move", "nobody", arg(&other)])
        .refused(1, "unknown-workspace");
    person
        .run(&["workspace", "move", "-x", arg(&other)])
        .failed(2);
    assert_eq!(
        person.json(&["workspace", "list"])["workspaces"][0]["root"],
        arg(&old)
    );
}

#[test]
fn a_workspace_with_a_managed_worktree_is_not_moved() {
    let world = World::new();
    let old = factory(&world);
    world
        .person()
        .in_directory(&old)
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "t1", "--base", "main",
        ])
        .ok();
    let new = world.root().join("roots/moved");
    fs::rename(&old, &new).unwrap();
    let ran = world
        .person()
        .run(&["workspace", "move", "factory", arg(&new)]);
    let message = ran.refused(1, "managed-worktrees-exist");
    assert!(message.contains("factory/forge t1"), "{message}");
    assert!(
        message.ends_with("hint: forge-workspaces worktree list --workspace factory\n"),
        "{message}"
    );
    assert_eq!(
        world.person().json(&["workspace", "list"])["workspaces"][0]["root"],
        arg(&old)
    );
}

#[test]
fn a_workspace_is_removed_with_its_projects() {
    let world = World::new();
    let root = factory(&world);
    world.workspace("other");
    let person = world.person();
    assert_eq!(
        person.json(&["workspace", "remove", "factory"]),
        json!({"workspace": "factory", "removed": true})
    );
    assert_eq!(
        person.json(&["workspace", "list"])["workspaces"],
        json!([{"id": "other", "root": arg(&world.root().join("roots/other"))}])
    );
    person
        .run(&["project", "list", "--workspace", "factory"])
        .refused(1, "unknown-workspace");
    // The Repositories stay where they are.
    assert!(root.join("forge/.git").is_dir());
    // Removing it again, or a typo, is refused rather than reported as done.
    assert_eq!(
        person
            .run(&["workspace", "remove", "factory"])
            .refused(1, "unknown-workspace"),
        "no Workspace factory is registered on this machine.\nhint: forge-workspaces workspace list\n"
    );
    person
        .run(&["workspace", "remove", "factory", "--json"])
        .refused_json(1, "unknown-workspace");
    // The id and the root are free again, with none of the old Projects.
    person
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();
    assert_eq!(
        person.json(&["project", "list", "--workspace", "factory"])["projects"],
        json!([])
    );
}

#[test]
fn a_workspace_with_a_managed_worktree_is_not_removed() {
    let world = World::new();
    let root = factory(&world);
    let person = world.person().in_directory(&root);
    person
        .run(&[
            "worktree", "create", "engine", "t1", "--branch", "t1", "--base", "main",
        ])
        .ok();
    let message = person
        .run(&["workspace", "remove", "factory", "--json"])
        .refused_json(1, "managed-worktrees-exist");
    assert!(message.contains("factory/engine t1"), "{message}");
    assert_eq!(
        person.json(&["project", "list"])["projects"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        person.json(&["worktree", "list"])["worktrees"][0]["id"],
        "t1"
    );
}

#[test]
fn a_moved_repository_is_repaired_with_project_move() {
    let world = World::new();
    let root = factory(&world);
    fs::create_dir(root.join("tools")).unwrap();
    fs::rename(root.join("forge"), root.join("tools/forge")).unwrap();
    let person = world.person().in_directory(&root);
    assert_eq!(
        person.json(&["project", "info", "forge"])["project"]["facts"],
        json!(["repository-missing"])
    );
    let moved = person.json(&["project", "move", "forge", "tools/forge"]);
    assert_eq!(
        moved,
        json!({
            "project": {
                "reference": "factory/forge",
                "workspace": "factory",
                "slug": "forge",
                "repository": "tools/forge",
                "repository_path": arg(&root.join("tools/forge")),
                "setup_hook": null,
                "facts": [],
            },
            "moved": true,
        })
    );
    assert_eq!(
        world
            .person()
            .in_directory(root.join("tools/forge"))
            .json(&["here"])["project"]["reference"],
        "factory/forge"
    );
    // Sending it again, as a client does whose answer was lost, changes nothing; from outside
    // the root a Project Reference names it.
    assert_eq!(
        world
            .person()
            .run(&[
                "project",
                "move",
                "factory/forge",
                arg(&root.join("tools/forge"))
            ])
            .ok(),
        "Project factory/forge was already at tools/forge\n"
    );
}

#[test]
fn a_project_move_to_a_path_failing_the_project_rules_is_refused() {
    let world = World::new();
    let root = factory(&world);
    let other = world.workspace("other");
    repository(&other.join("forge"));
    fs::create_dir(root.join("forge/src")).unwrap();
    let person = world.person().in_directory(&root);
    let refused = |path: &str, word: &str| {
        person
            .run(&["project", "move", "forge", path])
            .refused(1, word);
    };
    refused("forge/src", "not-repository-top-level");
    refused("libs/engine", "repository-registered");
    refused("nowhere", "path-missing");
    refused(arg(&other.join("forge")), "repository-outside-root");
    refused("libs", "not-a-repository");
    person
        .run(&["project", "move", "nothing", "forge"])
        .refused(1, "unknown-project");
    person
        .run(&["project", "move", "other/forge", "forge"])
        .refused(1, "other-workspace");
    assert_eq!(
        person.json(&["project", "info", "forge"])["project"]["repository"],
        "forge"
    );
}

#[test]
fn a_project_with_a_managed_worktree_is_not_moved() {
    let world = World::new();
    let root = factory(&world);
    let person = world.person().in_directory(&root);
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "t1", "--base", "main",
        ])
        .ok();
    repository(&root.join("forge-2"));
    let message = person
        .run(&["project", "move", "forge", "forge-2"])
        .refused(1, "managed-worktrees-exist");
    assert!(message.contains("factory/forge t1"), "{message}");
    assert!(
        message.ends_with("hint: forge-workspaces worktree list --project factory/forge\n"),
        "{message}"
    );
    // Another Project of the Workspace moves all the same.
    fs::rename(root.join("libs/engine"), root.join("engine")).unwrap();
    person.run(&["project", "move", "engine", "engine"]).ok();
}

#[test]
fn a_project_without_managed_worktrees_is_removed() {
    let world = World::new();
    let root = factory(&world);
    let person = world.person().in_directory(&root);
    assert_eq!(
        person.json(&["project", "remove", "engine"]),
        json!({"project": "factory/engine", "removed": true})
    );
    assert_eq!(
        person.json(&["project", "list"])["projects"][0]["reference"],
        "factory/forge"
    );
    assert_eq!(
        person.json(&["project", "list"])["projects"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(root.join("libs/engine/.git").is_dir());
    // Removing it again, or a typo, is refused rather than reported as done.
    world
        .person()
        .run(&["project", "remove", "factory/engine"])
        .refused(1, "unknown-project");
    person
        .run(&["project", "remove", "engine", "--json"])
        .refused_json(1, "unknown-project");
    // The selector rules hold as for every Project command.
    world
        .person()
        .run(&["project", "remove", "forge"])
        .refused(1, "no-workspace");
    // The Slug and the Repository are free again.
    person
        .run(&["project", "add", "engine", "libs/engine"])
        .ok();
}

#[test]
fn a_project_with_a_managed_worktree_is_not_removed() {
    let world = World::new();
    let root = factory(&world);
    let person = world.person().in_directory(&root);
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "t1", "--base", "main",
        ])
        .ok();
    let message = person
        .run(&["project", "remove", "forge"])
        .refused(1, "managed-worktrees-exist");
    assert!(
        message.starts_with("the Project factory/forge cannot be removed"),
        "{message}"
    );
    assert_eq!(
        person.json(&["project", "info", "forge"])["managed_worktrees"],
        1
    );
    // Another Project of the Workspace is removed all the same.
    person.run(&["project", "remove", "engine"]).ok();
}
