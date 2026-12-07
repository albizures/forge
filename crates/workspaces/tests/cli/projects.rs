//! Registering Projects in a Workspace, and listing, inspecting and editing them.
use crate::support::{World, arg, git, repository};
use serde_json::json;
use std::{fs, os::unix::fs::symlink};

#[test]
fn a_project_is_added_at_the_current_directory_and_listed() {
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    let added = world
        .person()
        .in_directory(&forge)
        .json(&["project", "add", "forge"]);
    assert_eq!(
        added,
        json!({
            "project": {
                "reference": "factory/forge",
                "workspace": "factory",
                "slug": "forge",
                "repository": "forge",
                "repository_path": arg(&forge),
                "setup_hook": null,
                "facts": [],
            },
            "added": true,
        })
    );
}

#[test]
fn a_project_is_added_at_a_given_path_at_any_depth_and_the_root_as_dot() {
    let world = World::new();
    let root = world.workspace("single");
    repository(&root);
    let deep = repository(&root.join("libs/deep/engine"));
    let person = world.person().in_directory(&root);
    person
        .run(&["project", "add", "engine", "libs/deep/engine"])
        .ok();
    let added = person.json(&["project", "add", "single", "."]);
    assert_eq!(added["project"]["repository"], ".");
    assert_eq!(added["project"]["repository_path"], arg(&root));
    // A Project Reference names the new Project as well, and an absolute path is fine.
    let tools = repository(&root.join("tools"));
    person
        .run(&["project", "add", "single/tools", arg(&tools)])
        .ok();

    assert_eq!(
        person.json(&["project", "list"]),
        json!({"workspace": "single", "projects": [
            {"reference": "single/engine", "workspace": "single", "slug": "engine",
             "repository": "libs/deep/engine", "repository_path": arg(&deep),
             "setup_hook": null, "facts": []},
            {"reference": "single/single", "workspace": "single", "slug": "single",
             "repository": ".", "repository_path": arg(&root),
             "setup_hook": null, "facts": []},
            {"reference": "single/tools", "workspace": "single", "slug": "tools",
             "repository": "tools", "repository_path": arg(&tools),
             "setup_hook": null, "facts": []},
        ]})
    );
    assert_eq!(
        person.run(&["project", "list"]).ok(),
        "PROJECT        REPOSITORY        SETUP HOOK  FACTS\n\
         single/engine  libs/deep/engine  no\n\
         single/single  .                 no\n\
         single/tools   tools             no\n"
    );
}

#[test]
fn adding_the_same_project_again_changes_nothing() {
    let world = World::new();
    let root = world.workspace("factory");
    repository(&root.join("forge"));
    let person = world.person().in_directory(&root);
    assert_eq!(
        person.run(&["project", "add", "forge", "forge"]).ok(),
        "added Project factory/forge with its Repository at forge\n"
    );
    let again = person.json(&["project", "add", "forge", "forge"]);
    assert_eq!(again["added"], false);
    assert_eq!(
        person.run(&["project", "add", "forge", "forge"]).ok(),
        "Project factory/forge was already registered with its Repository at forge\n"
    );
    // With another Setup Hook it is no repeat.
    let ran = person.run(&["project", "add", "forge", "forge", "--setup-hook", "make"]);
    let message = ran.refused(1, "project-exists");
    assert!(message.contains("project edit"), "{message}");
}

#[test]
fn an_empty_workspace_says_how_to_add_a_project() {
    let world = World::new();
    let root = world.workspace("factory");
    assert_eq!(
        world
            .person()
            .in_directory(&root)
            .run(&["project", "list"])
            .ok(),
        "Workspace factory has no Projects. Add one with forge-workspaces project add <slug> [<path>].\n"
    );
}

#[test]
fn what_cannot_be_a_projects_repository_is_refused() {
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    let elsewhere = repository(&world.root().join("elsewhere"));
    symlink(&elsewhere, root.join("link-out")).unwrap();
    fs::create_dir(forge.join("src")).unwrap();
    git(&forge, &["worktree", "add", "-q", "../linked"]);
    git(&root, &["init", "-q", "--bare", "bare.git"]);
    repository(&root.join(".forge-workspaces/forge/t1"));
    fs::create_dir(root.join("plain")).unwrap();
    fs::write(root.join("file"), "").unwrap();

    let person = world.person().in_directory(&root);
    for (path, word, says) in [
        (arg(&elsewhere), "repository-outside-root", "outside"),
        ("link-out", "repository-outside-root", "outside"),
        (
            "forge/src",
            "not-repository-top-level",
            "below its top level",
        ),
        ("linked", "linked-worktree", "linked worktree"),
        ("bare.git", "bare-repository", "bare"),
        (
            ".forge-workspaces/forge/t1",
            "repository-in-worktree-root",
            ".forge-workspaces",
        ),
        ("plain", "not-a-repository", "no git repository"),
        ("file", "not-a-repository", "no git repository"),
        ("missing", "path-missing", "does not exist"),
    ] {
        let ran = person.run(&["project", "add", "new", path, "--json"]);
        let message = ran.refused_json(1, word);
        assert!(message.contains(says), "{path}: {message}");
    }
    assert_eq!(
        person.json(&["project", "list"]),
        json!({"workspace": "factory", "projects": []})
    );
}

#[test]
fn a_taken_slug_or_repository_and_a_slug_breaking_the_id_rule_are_refused() {
    let world = World::new();
    let root = world.workspace("factory");
    repository(&root.join("forge"));
    repository(&root.join("other"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();

    let ran = person.run(&["project", "add", "forge", "other"]);
    assert_eq!(
        ran.refused(1, "project-exists"),
        "the Project factory/forge is already registered with the Repository at forge. \
         Slugs are immutable and unique in their Workspace.\n\
         hint: forge-workspaces project info factory/forge\n"
    );
    // The same Repository through another spelling of its path.
    let ran = person.run(&["project", "add", "again", "./forge/", "--json"]);
    let message = ran.refused_json(1, "repository-registered");
    assert!(message.contains("factory/forge"), "{message}");

    let long = "a".repeat(65);
    for slug in [
        "_a", "a.b", "a b", "förge", &long, "factory/", "/forge", "a/b/c",
    ] {
        let ran = person.run(&["project", "add", slug, "other", "--json"]);
        ran.refused_json(1, "invalid-id");
    }
    person
        .run(&["project", "add", &"a".repeat(64), "other"])
        .ok();
}

#[test]
fn info_shows_the_repository_the_setup_hook_and_the_managed_worktree_count() {
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    let person = world.person().in_directory(&root);
    person
        .run(&[
            "project",
            "add",
            "forge",
            "forge",
            "--setup-hook",
            "pnpm install",
        ])
        .ok();
    assert_eq!(
        person.json(&["project", "info", "forge"]),
        json!({
            "project": {
                "reference": "factory/forge",
                "workspace": "factory",
                "slug": "forge",
                "repository": "forge",
                "repository_path": arg(&forge),
                "setup_hook": "pnpm install",
                "facts": [],
            },
            "managed_worktrees": 0,
        })
    );
    assert_eq!(
        person.run(&["project", "info", "factory/forge"]).ok(),
        format!(
            "project            factory/forge\n\
             repository         forge\n\
             repository path    {}\n\
             setup hook         pnpm install\n\
             managed worktrees  0\n",
            arg(&forge)
        )
    );
    let ran = person.run(&["project", "info", "nothing"]);
    assert_eq!(
        ran.refused(1, "unknown-project"),
        "Workspace factory has no Project nothing.\n\
         hint: forge-workspaces project list --workspace factory\n"
    );
}

#[test]
fn a_deleted_repository_shows_as_repository_missing() {
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    repository(&root.join("other"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();
    person.run(&["project", "add", "other", "other"]).ok();
    fs::remove_dir_all(&forge).unwrap();

    let listed = person.json(&["project", "list"]);
    assert_eq!(
        listed["projects"][0]["facts"],
        json!(["repository-missing"])
    );
    assert_eq!(listed["projects"][1]["facts"], json!([]));
    assert_eq!(
        person.run(&["project", "list"]).ok(),
        "PROJECT        REPOSITORY  SETUP HOOK  FACTS\n\
         factory/forge  forge       no          repository-missing\n\
         factory/other  other       no\n"
    );
    let info = person.json(&["project", "info", "forge"]);
    assert_eq!(info["project"]["facts"], json!(["repository-missing"]));
    let shown = person.run(&["project", "info", "forge"]).ok();
    assert!(
        shown.ends_with("facts              repository-missing\n"),
        "{shown}"
    );
    // A folder without its repository is just as gone.
    fs::create_dir(&forge).unwrap();
    let info = person.json(&["project", "info", "forge"]);
    assert_eq!(info["project"]["facts"], json!(["repository-missing"]));
}

#[test]
fn the_setup_hook_is_set_changed_and_cleared() {
    let world = World::new();
    let root = world.workspace("factory");
    repository(&root.join("forge"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();
    let hook = |person: &crate::support::Caller| {
        person.json(&["project", "info", "forge"])["project"]["setup_hook"].clone()
    };
    assert_eq!(hook(&person), json!(null));

    assert_eq!(
        person
            .run(&["project", "edit", "forge", "--setup-hook", "cargo build"])
            .ok(),
        "Project factory/forge now has the Setup Hook cargo build\n"
    );
    assert_eq!(hook(&person), "cargo build");
    assert_eq!(
        person.run(&["project", "list"]).ok(),
        "PROJECT        REPOSITORY  SETUP HOOK  FACTS\n\
         factory/forge  forge       yes\n"
    );
    let edited = person.json(&["project", "edit", "forge", "--setup-hook", "make"]);
    assert_eq!(edited["project"]["setup_hook"], "make");
    assert_eq!(hook(&person), "make");

    assert_eq!(
        person
            .run(&["project", "edit", "forge", "--clear-setup-hook"])
            .ok(),
        "Project factory/forge now has no Setup Hook\n"
    );
    assert_eq!(hook(&person), json!(null));

    // Exactly one of the two, and never an empty hook.
    person
        .run(&["project", "edit", "forge"])
        .refused(2, "usage");
    person
        .run(&[
            "project",
            "edit",
            "forge",
            "--setup-hook",
            "x",
            "--clear-setup-hook",
        ])
        .refused(2, "usage");
    person
        .run(&["project", "edit", "forge", "--setup-hook", " ", "--json"])
        .refused_json(1, "invalid-setup-hook");
    person
        .run(&["project", "add", "other", "forge", "--setup-hook", ""])
        .refused(1, "invalid-setup-hook");
    person
        .run(&["project", "edit", "missing", "--clear-setup-hook", "--json"])
        .refused_json(1, "unknown-project");
}
