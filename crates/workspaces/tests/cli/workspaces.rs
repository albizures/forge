//! Registering Workspaces and listing them.
use crate::support::{World, arg};
use serde_json::json;
use std::{fs, os::unix::fs::symlink};

#[test]
fn a_workspace_is_added_with_its_root_and_listed() {
    let world = World::new();
    let root = world.new_root("factory");
    let added = world
        .person()
        .json(&["workspace", "add", "factory", arg(&root)]);
    assert_eq!(
        added,
        json!({"workspace": {"id": "factory", "root": arg(&root)}, "added": true})
    );
    let other = world.new_root("other");
    let shown = world
        .person()
        .run(&["workspace", "add", "a-1_B", arg(&other)])
        .ok();
    assert_eq!(shown, format!("added Workspace a-1_B at {}\n", arg(&other)));

    assert_eq!(
        world.person().json(&["workspace", "list"]),
        json!({"workspaces": [
            {"id": "a-1_B", "root": arg(&other)},
            {"id": "factory", "root": arg(&root)},
        ]})
    );
    assert_eq!(
        world.person().run(&["workspace", "list"]).ok(),
        format!(
            "WORKSPACE  ROOT\na-1_B      {}\nfactory    {}\n",
            arg(&other),
            arg(&root)
        )
    );
}

#[test]
fn with_no_workspaces_the_list_says_how_to_add_one() {
    let world = World::new();
    assert_eq!(
        world.person().run(&["workspace", "list"]).ok(),
        "no Workspaces are registered. Add one with forge-workspaces workspace add <id> [<root>].\n"
    );
}

#[test]
fn the_root_defaults_to_the_current_directory() {
    let world = World::new();
    let root = world.new_root("factory");
    let added = world
        .person()
        .in_directory(&root)
        .json(&["workspace", "add", "factory"]);
    assert_eq!(added["workspace"]["root"], arg(&root));
}

#[test]
fn a_relative_or_symlinked_root_is_stored_as_its_real_path() {
    let world = World::new();
    let root = world.new_root("factory");
    let relative = world
        .person()
        .in_directory(world.root().join("work"))
        .json(&["workspace", "add", "factory", "../roots/./factory/"]);
    assert_eq!(relative["workspace"]["root"], arg(&root));

    let real = world.new_root("real");
    let link = world.root().join("link");
    symlink(&real, &link).unwrap();
    let linked = world
        .person()
        .json(&["workspace", "add", "linked", arg(&link)]);
    assert_eq!(linked["workspace"]["root"], arg(&real));
    // A shell inside the link adds the real path as well.
    let inside = world.root().join("link-inside");
    symlink(world.new_root("inside"), &inside).unwrap();
    let from_link = world
        .person()
        .in_directory(&inside)
        .json(&["workspace", "add", "inside"]);
    assert_eq!(
        from_link["workspace"]["root"],
        arg(&world.root().join("roots/inside"))
    );
}

#[test]
fn adding_the_same_workspace_again_changes_nothing() {
    let world = World::new();
    let root = world.new_root("factory");
    let person = world.person();
    person
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();
    let again = person.json(&["workspace", "add", "factory", arg(&root)]);
    assert_eq!(
        again,
        json!({"workspace": {"id": "factory", "root": arg(&root)}, "added": false})
    );
    assert_eq!(
        person
            .run(&["workspace", "add", "factory", arg(&root)])
            .ok(),
        format!(
            "Workspace factory was already registered at {}\n",
            arg(&root)
        )
    );
    let listed = person.json(&["workspace", "list"]);
    assert_eq!(listed["workspaces"].as_array().unwrap().len(), 1);
}

#[test]
fn an_id_that_breaks_the_id_rule_is_refused() {
    let world = World::new();
    let root = world.new_root("factory");
    let long = "a".repeat(65);
    for id in ["", "_a", "a.b", "a/b", "a b", "fäctory", &long] {
        let ran = world
            .person()
            .run(&["workspace", "add", id, arg(&root), "--json"]);
        let message = ran.refused_json(1, "invalid-id");
        assert!(message.contains("1 to 64"), "{message}");
    }
    // One that starts with '-' is no id but a flag.
    world
        .person()
        .run(&["workspace", "add", "-a", arg(&root)])
        .refused(2, "usage");
    let most = "a".repeat(64);
    world
        .person()
        .run(&["workspace", "add", &most, arg(&root)])
        .ok();
}

#[test]
fn a_duplicate_id_is_refused() {
    let world = World::new();
    let (first, second) = (world.new_root("first"), world.new_root("second"));
    world
        .person()
        .run(&["workspace", "add", "factory", arg(&first)])
        .ok();
    let ran = world
        .person()
        .run(&["workspace", "add", "factory", arg(&second)]);
    assert_eq!(
        ran.refused(1, "workspace-exists"),
        format!(
            "Workspace factory is already registered at {}. Workspace Ids are immutable and unique on this machine.\n\
             hint: forge-workspaces workspace list\n",
            arg(&first)
        )
    );
    let ran = world
        .person()
        .run(&["workspace", "add", "factory", arg(&second), "--json"]);
    ran.refused_json(1, "workspace-exists");
}

#[test]
fn a_missing_root_or_one_that_is_no_directory_is_refused() {
    let world = World::new();
    let missing = world.root().join("roots/missing");
    let ran = world
        .person()
        .run(&["workspace", "add", "factory", arg(&missing), "--json"]);
    ran.refused_json(1, "root-missing");
    let dangling = world.root().join("dangling");
    symlink(&missing, &dangling).unwrap();
    let ran = world
        .person()
        .run(&["workspace", "add", "factory", arg(&dangling)]);
    ran.refused(1, "root-missing");

    let file = world.root().join("roots/file");
    fs::write(&file, "").unwrap();
    let ran = world
        .person()
        .run(&["workspace", "add", "factory", arg(&file), "--json"]);
    ran.refused_json(1, "root-not-directory");
    let under_file = file.join("below");
    let ran = world
        .person()
        .run(&["workspace", "add", "factory", arg(&under_file)]);
    ran.refused(1, "root-not-directory");
    assert_eq!(
        world.person().json(&["workspace", "list"]),
        json!({"workspaces": []})
    );
}

#[test]
fn a_root_that_overlaps_another_root_is_refused() {
    let world = World::new();
    let root = world.new_root("factory");
    world
        .person()
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();

    let inside = world.new_root("factory/deep/inside");
    let ran = world
        .person()
        .run(&["workspace", "add", "inside", arg(&inside)]);
    assert_eq!(
        ran.refused(1, "root-overlap"),
        format!(
            "{} lies inside {}, the root of Workspace factory. Every path belongs to at most one Workspace.\n\
             hint: forge-workspaces workspace list\n",
            arg(&inside),
            arg(&root)
        )
    );
    let holder = world.root().join("roots");
    let ran = world
        .person()
        .run(&["workspace", "add", "holder", arg(&holder), "--json"]);
    let message = ran.refused_json(1, "root-overlap");
    assert!(message.contains(" holds "), "{message}");
    let ran = world
        .person()
        .run(&["workspace", "add", "same", arg(&root), "--json"]);
    let message = ran.refused_json(1, "root-overlap");
    assert!(
        message.contains("is already the root of Workspace factory"),
        "{message}"
    );
    // A sibling whose name starts the same does not overlap.
    let sibling = world.new_root("factory-two");
    world
        .person()
        .run(&["workspace", "add", "two", arg(&sibling)])
        .ok();
}

#[test]
fn a_root_inside_a_worktree_root_is_refused() {
    let world = World::new();
    let root = world.new_root("factory");
    world
        .person()
        .run(&["workspace", "add", "factory", arg(&root)])
        .ok();
    // In a registered Workspace's Worktree Root, and in one of a Workspace that is gone.
    let worktree = world.new_root("factory/.forge-workspaces/forge/t1");
    let orphan = world.new_root("old/.forge-workspaces");
    for path in [&worktree, &orphan] {
        let ran = world
            .person()
            .run(&["workspace", "add", "other", arg(path), "--json"]);
        let message = ran.refused_json(1, "root-in-worktree-root");
        assert!(message.contains(".forge-workspaces"), "{message}");
    }
    // Also through a link that hides it.
    let link = world.root().join("hidden");
    symlink(&worktree, &link).unwrap();
    let ran = world
        .person()
        .run(&["workspace", "add", "other", arg(&link)]);
    ran.refused(1, "root-in-worktree-root");
}
