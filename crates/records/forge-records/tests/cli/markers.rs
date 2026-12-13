//! The Workspace Marker: `workspace link` and `unlink`, the walk up from the working directory,
//! the order in which `--workspace`, a Project Reference and the marker choose a Workspace, and
//! `here`.
use crate::support::{Caller, World, arg, short};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

/// Workspaces `a` and `b`, each with a Project `x`, and a caller outside every linked folder.
fn world() -> (World, Caller) {
    let world = World::new();
    let caller = world.person().in_directory(world.root());
    for id in ["a", "b"] {
        caller.json(&["workspace", "add", id]);
        caller.json(&["project", "add", "x", "--workspace", id]);
    }
    (world, caller)
}

/// A new folder under the World's root, with its parents.
fn folder(world: &World, path: &str) -> PathBuf {
    let folder = world.root().join(path);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn marker(folder: &Path) -> PathBuf {
    folder.join(".forge-records")
}

/// The Workspace `here` reports for a caller.
fn selected(caller: &Caller) -> Value {
    caller.json(&["here"])["workspace"].clone()
}

#[test]
fn link_writes_the_one_key_into_the_canonical_folder_defaulting_to_the_cwd() {
    let (world, caller) = world();
    let linked = folder(&world, "factory");
    assert_eq!(
        caller.json(&["workspace", "link", "a", arg(&linked)]),
        json!({"workspace": "a", "marker": marker(&linked), "written": true})
    );
    assert_eq!(
        fs::read_to_string(marker(&linked)).unwrap(),
        "workspace = \"a\"\n"
    );

    // The current directory by default, and a relative <dir> is taken from it.
    let here = folder(&world, "here");
    let inside = caller.clone().in_directory(&here);
    assert_eq!(
        inside.run(&["workspace", "link", "b"]).ok(),
        format!("Linked {} to b\n", marker(&here).display())
    );
    let relative = folder(&world, "here2/sub");
    world
        .person()
        .in_directory(world.root().join("here2"))
        .json(&["workspace", "link", "b", "sub"]);
    assert!(marker(&relative).is_file());

    // Through a symlink, the marker goes into the canonical folder.
    let target = folder(&world, "target");
    let alias = world.root().join("alias");
    symlink(&target, &alias).unwrap();
    assert_eq!(
        caller.json(&["workspace", "link", "a", arg(&alias)])["marker"],
        json!(marker(&target))
    );
    assert!(marker(&target).is_file());
}

#[test]
fn linking_the_same_id_again_and_inside_a_git_repository_succeeds() {
    let (world, caller) = world();
    let repository = folder(&world, "repository");
    fs::create_dir(repository.join(".git")).unwrap();
    let nested = folder(&world, "repository/crates/app");
    caller.json(&["workspace", "link", "a", arg(&nested)]);
    assert_eq!(
        caller.json(&["workspace", "link", "a", arg(&nested)]),
        json!({"workspace": "a", "marker": marker(&nested), "written": false})
    );
    assert_eq!(
        caller.run(&["workspace", "link", "a", arg(&nested)]).ok(),
        format!("{} already links a\n", marker(&nested).display())
    );
    assert_eq!(
        fs::read_to_string(marker(&nested)).unwrap(),
        "workspace = \"a\"\n"
    );
}

#[test]
fn link_refuses_an_unknown_id_a_marker_above_another_id_and_a_missing_folder() {
    let (world, caller) = world();
    let top = folder(&world, "top");
    let below = folder(&world, "top/below/deeper");

    let message = caller
        .run(&["workspace", "link", "nowhere", arg(&top)])
        .refused(1, "unknown-workspace");
    assert!(
        message.contains("hint: forge-records workspace add nowhere"),
        "{message}"
    );
    assert!(!marker(&top).exists());

    caller.json(&["workspace", "link", "a", arg(&top)]);
    for id in ["a", "b"] {
        let message = caller
            .run(&["workspace", "link", id, arg(&below), "--json"])
            .refused_json(1, "marker-above");
        assert!(
            message.contains(&marker(&top).display().to_string()),
            "{message}"
        );
    }
    assert!(!marker(&below).exists());

    let message = caller
        .run(&["workspace", "link", "b", arg(&top)])
        .refused(1, "marker-exists");
    assert!(message.contains("links Workspace a"), "{message}");
    assert!(
        message.contains("hint: forge-records workspace unlink"),
        "{message}"
    );
    assert_eq!(
        fs::read_to_string(marker(&top)).unwrap(),
        "workspace = \"a\"\n"
    );

    let file = world.root().join("file");
    fs::write(&file, "").unwrap();
    for missing in [world.root().join("missing"), file] {
        caller
            .run(&["workspace", "link", "a", arg(&missing)])
            .refused(1, "invalid-folder");
    }
}

#[test]
fn unlink_removes_the_marker_in_its_folder_only() {
    let (world, caller) = world();
    let top = folder(&world, "top");
    let below = folder(&world, "top/below");
    caller.json(&["workspace", "link", "a", arg(&top)]);
    let message = caller
        .run(&["workspace", "unlink", arg(&below)])
        .refused(1, "no-marker");
    assert!(message.contains(&below.display().to_string()), "{message}");
    caller
        .clone()
        .in_directory(&below)
        .run(&["workspace", "unlink", "--json"])
        .refused_json(1, "no-marker");
    assert!(marker(&top).is_file());
    assert_eq!(
        caller
            .clone()
            .in_directory(&top)
            .json(&["workspace", "unlink"]),
        json!({"marker": marker(&top), "removed": true})
    );
    assert!(!marker(&top).exists());
    // A broken marker is removed all the same.
    fs::write(marker(&top), "nonsense").unwrap();
    assert_eq!(
        caller.run(&["workspace", "unlink", arg(&top)]).ok(),
        format!("Removed {}\n", marker(&top).display())
    );
    assert!(!marker(&top).exists());
}

#[test]
fn the_walk_finds_the_nearest_marker_from_subfolders_and_through_symlinks() {
    let (world, caller) = world();
    let outer = folder(&world, "outer");
    let inner = folder(&world, "outer/one/inner");
    let deep = folder(&world, "outer/one/inner/two/three");
    caller.json(&["workspace", "link", "a", arg(&outer)]);
    // A nested marker cannot be linked, but one may be written or checked in by hand.
    fs::write(marker(&inner), "workspace = \"b\"\n").unwrap();
    let at = |path: &Path| caller.clone().in_directory(path);
    assert_eq!(selected(&at(&outer)), "a");
    assert_eq!(selected(&at(&outer.join("one"))), "a");
    assert_eq!(selected(&at(&inner)), "b");
    assert_eq!(selected(&at(&deep)), "b");

    // A shell in a symlink resolves like the symlink's target.
    let alias = folder(&world, "elsewhere").join("alias");
    symlink(&deep, &alias).unwrap();
    assert_eq!(selected(&at(&alias)), "b");
    // The process's own working directory is already resolved; one given as is, as a shell's
    // `$PWD` would be, resolves the same.
    let here: Value =
        serde_json::from_str(&at(&alias).run_with(short(), &["here", "--json"]).ok()).unwrap();
    assert_eq!(here["workspace"], "b");
    let shortcut = world.root().join("shortcut");
    symlink(&outer, &shortcut).unwrap();
    assert_eq!(selected(&at(&shortcut)), "a");
}

#[test]
fn a_malformed_or_unreadable_marker_stops_the_walk_and_names_its_path() {
    let (world, caller) = world();
    let outer = folder(&world, "outer");
    let inner = folder(&world, "outer/inner");
    caller.json(&["workspace", "link", "a", arg(&outer)]);
    let at_inner = caller.clone().in_directory(&inner);
    for malformed in [
        "",
        "workspace = a",
        "workspace = \"a\"\nproject = \"x\"",
        "workspace = \"a/b\"",
        "id = \"a\"",
        "[workspace]",
    ] {
        fs::write(marker(&inner), malformed).unwrap();
        let message = at_inner
            .run(&["record", "list", "--json"])
            .refused_json(1, "marker-invalid");
        assert!(
            message.contains(&marker(&inner).display().to_string()),
            "{malformed:?}: {message}"
        );
    }
    fs::remove_file(marker(&inner)).unwrap();
    fs::create_dir(marker(&inner)).unwrap();
    at_inner.run(&["here"]).refused(1, "marker-invalid");
    fs::remove_dir(marker(&inner)).unwrap();

    fs::write(marker(&inner), "workspace = \"b\"\n").unwrap();
    fs::set_permissions(marker(&inner), fs::Permissions::from_mode(0o000)).unwrap();
    // Whoever may read anything regardless (root) cannot see this case.
    if fs::read(marker(&inner)).is_err() {
        let message = at_inner.run(&["here"]).refused(1, "marker-invalid");
        assert!(
            message.contains(&marker(&inner).display().to_string()),
            "{message}"
        );
    }
}

#[test]
fn with_no_marker_up_to_the_root_a_workspace_must_be_chosen() {
    let (_world, caller) = world();
    for args in [
        &["here"][..],
        &["record", "list"],
        &["ready"],
        &["project", "list"],
        &["task", "open", "--body", "x", "--project", "x"],
    ] {
        let message = caller.run(args).refused(1, "workspace-selection-required");
        assert!(message.contains("--workspace"), "{message}");
        assert!(
            message.contains("hint: forge-records workspace link"),
            "{message}"
        );
    }
    // Commands that need no Workspace still run.
    caller.json(&["workspace", "list"]);
}

#[test]
fn workspace_beats_the_marker_and_a_project_reference_names_its_own_workspace() {
    let (world, caller) = world();
    let linked = folder(&world, "linked-to-a");
    caller.json(&["workspace", "link", "a", arg(&linked)]);
    let inside = caller.clone().in_directory(&linked);
    let workspace_of = |args: &[&str]| {
        inside.json(&[&["task", "open", "--body", "x"], args].concat())["workspace_id"].clone()
    };
    assert_eq!(workspace_of(&["--no-projects"]), "a");
    assert_eq!(workspace_of(&["--project", "x"]), "a");
    assert_eq!(workspace_of(&["--no-projects", "--workspace", "b"]), "b");
    assert_eq!(workspace_of(&["--project", "b/x"]), "b");
    assert_eq!(
        inside.json(&["project", "list", "--workspace", "b"])["projects"][0]["reference"],
        "b/x"
    );
    assert_eq!(
        inside.json(&["project", "edit", "b/x", "--remote-url", "u"])["reference"],
        "b/x"
    );

    let message = inside
        .run(&[
            "task",
            "open",
            "--body",
            "x",
            "--workspace",
            "a",
            "--project",
            "b/x",
        ])
        .refused(1, "workspace-conflict");
    assert!(message.contains("b/x"), "{message}");
    inside
        .run(&["project", "remove", "b/x", "--workspace", "a"])
        .refused(1, "workspace-conflict");
    inside
        .run(&[
            "wayfinder",
            "open",
            "--body",
            "x",
            "--project",
            "a/x",
            "--project",
            "b/x",
        ])
        .refused(1, "cross-workspace-record");
}

#[test]
fn here_shows_the_workspace_its_source_and_its_projects() {
    let (world, caller) = world();
    let linked = folder(&world, "linked");
    caller.json(&["workspace", "link", "a", arg(&linked)]);
    caller.json(&[
        "project",
        "add",
        "y",
        "--remote-url",
        "git@example.test:y",
        "--workspace",
        "a",
    ]);
    let inside = caller.clone().in_directory(linked.join("."));
    assert_eq!(
        inside.json(&["here"]),
        json!({
            "workspace": "a",
            "source": {"kind": "marker", "path": marker(&linked)},
            "projects": [
                {"reference": "a/x", "workspace": "a", "slug": "x", "remote_url": null},
                {"reference": "a/y", "workspace": "a", "slug": "y",
                    "remote_url": "git@example.test:y"},
            ],
        })
    );
    assert_eq!(
        inside.run(&["here"]).ok(),
        format!(
            "Workspace a\nSource {}\nProject a/x\t\nProject a/y\tgit@example.test:y\n",
            marker(&linked).display()
        )
    );
    assert_eq!(
        inside.json(&["here", "--workspace", "b"]),
        json!({
            "workspace": "b",
            "source": {"kind": "--workspace"},
            "projects": [{"reference": "b/x", "workspace": "b", "slug": "x", "remote_url": null}],
        })
    );
    assert_eq!(
        caller.run(&["here", "--workspace", "b"]).ok(),
        "Workspace b\nSource --workspace\nProject b/x\t\n"
    );
    caller
        .run(&["here", "--workspace", "nowhere"])
        .refused(1, "unknown-workspace");
}
