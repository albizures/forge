//! Opening a database that a released forge-workspaces wrote, when a Project was a Slug in a
//! Workspace. Its Slugs are Project Ids as they are: nothing is migrated.
use crate::support::{World, arg, git, repository};
use forge_workspaces::Limits;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{os::unix::fs::DirBuilderExt, path::Path};

/// Schema 1 as it was released, kept here as it was then.
const RELEASED: &str = "
    CREATE TABLE workspaces (
        id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 64),
        root TEXT NOT NULL UNIQUE CHECK (substr(root, 1, 1) = '/')
    ) STRICT;
    CREATE TABLE projects (
        workspace TEXT NOT NULL REFERENCES workspaces (id),
        slug TEXT NOT NULL CHECK (length(slug) BETWEEN 1 AND 64),
        repository TEXT NOT NULL CHECK (
            repository = '.' OR (length(repository) > 0 AND substr(repository, 1, 1) <> '/')
        ),
        setup_hook TEXT CHECK (setup_hook IS NULL OR length(setup_hook) > 0),
        PRIMARY KEY (workspace, slug),
        UNIQUE (workspace, repository)
    ) STRICT;
    CREATE TABLE worktrees (
        workspace TEXT NOT NULL,
        slug TEXT NOT NULL,
        worktree TEXT NOT NULL CHECK (length(worktree) BETWEEN 1 AND 64),
        state TEXT NOT NULL CHECK (state IN ('creating', 'hook-pending', 'ready', 'cleanup-required')),
        PRIMARY KEY (workspace, slug, worktree),
        FOREIGN KEY (workspace, slug) REFERENCES projects (workspace, slug)
    ) STRICT;
    PRAGMA application_id = 0x574b5350;
    PRAGMA user_version = 1;
";

/// Starts the daemon on a released database holding these rows.
fn open(world: &mut World, rows: &[(&str, &[&str])]) {
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(world.daemon_directory())
        .unwrap();
    let database = Connection::open(world.daemon_directory().join("workspaces.sqlite3")).unwrap();
    database.execute_batch(RELEASED).unwrap();
    for (insert, values) in rows {
        database
            .execute(insert, rusqlite::params_from_iter(*values))
            .unwrap();
    }
    database.close().unwrap();
    world.start(Limits::default());
}

/// A linked worktree at the fixed path, as a `create` left it.
fn linked(root: &Path, repository: &str, project: &str, id: &str) {
    let path = root.join(".forge-workspaces").join(project).join(id);
    git(
        &root.join(repository),
        &["worktree", "add", "-q", "-b", id, arg(&path)],
    );
    std::fs::write(root.join(".forge-workspaces/.gitignore"), "*\n").unwrap();
}

/// The schema the stopped daemon left, and whether it made a backup.
fn assert_not_migrated(world: &mut World) {
    world.stop();
    let directory = world.daemon_directory();
    let database = Connection::open(directory.join("workspaces.sqlite3")).unwrap();
    let schema: u32 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(schema, 1);
    assert!(!directory.join("backups").exists());
}

const WORKSPACE: &str = "INSERT INTO workspaces VALUES (?1, ?2)";
const PROJECT: &str = "INSERT INTO projects VALUES (?1, ?2, ?3, ?4)";
const PROJECT_WITHOUT_HOOK: &str = "INSERT INTO projects VALUES (?1, ?2, ?3, NULL)";
const WORKTREE: &str = "INSERT INTO worktrees VALUES (?1, ?2, ?3, ?4)";

#[test]
fn project_links_and_managed_worktrees_carry_on() {
    let mut world = World::without_daemon();
    let root = world.new_root("factory");
    let forge = repository(&root.join("forge"));
    let engine = repository(&root.join("libs/engine"));
    linked(&root, "forge", "forge", "t1");
    linked(&root, "forge", "forge", "t2");
    open(
        &mut world,
        &[
            (WORKSPACE, &["factory", arg(&root)]),
            (PROJECT, &["factory", "forge", "forge", "true"]),
            (
                PROJECT_WITHOUT_HOOK,
                &["factory", "life_engine", "libs/engine"],
            ),
            (WORKTREE, &["factory", "forge", "t1", "ready"]),
            (WORKTREE, &["factory", "forge", "t2", "hook-pending"]),
        ],
    );
    let person = world.person().in_directory(&root);
    assert_eq!(
        person.json(&["project", "list"]),
        json!({"workspace": "factory", "projects": [
            {"id": "forge", "workspace": "factory", "repository": "forge",
             "repository_path": arg(&forge), "setup_hook": "true", "facts": []},
            {"id": "life_engine", "workspace": "factory", "repository": "libs/engine",
             "repository_path": arg(&engine), "setup_hook": null, "facts": []},
        ]})
    );
    let listed = person.json(&["worktree", "list"]);
    let shown: Vec<[&str; 4]> = listed["worktrees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|worktree| {
            ["project", "id", "state", "branch"].map(|key| worktree[key].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        shown,
        [
            ["forge", "t1", "ready", "t1"],
            ["forge", "t2", "hook-pending", "t2"]
        ]
    );
    // The folders are where they are looked for, and the work in progress goes on.
    let here = world
        .person()
        .in_directory(root.join(".forge-workspaces/forge/t1"))
        .json(&["here"]);
    assert_eq!(here["project"]["id"], "forge");
    assert_eq!(here["worktree"]["id"], "t1");
    let (finished, _) = person
        .run(&[
            "worktree", "create", "forge", "t2", "--branch", "t2", "--json",
        ])
        .succeeded();
    let finished: Value = serde_json::from_str(&finished).unwrap();
    assert_eq!(finished["worktree"]["state"], "ready");
    assert_eq!(finished["created"], false);
    assert_eq!(
        person.json(&["worktree", "doctor"]),
        json!({"workspace": "factory", "findings": []})
    );
    assert_not_migrated(&mut world);
}

#[test]
fn one_slug_in_two_workspaces_is_one_project_linked_twice() {
    let mut world = World::without_daemon();
    let factory = world.new_root("factory");
    let lab = world.new_root("lab");
    let here = repository(&factory.join("forge"));
    let there = repository(&lab.join("clones/forge"));
    linked(&factory, "forge", "forge", "t1");
    linked(&lab, "clones/forge", "forge", "t1");
    open(
        &mut world,
        &[
            (WORKSPACE, &["factory", arg(&factory)]),
            (WORKSPACE, &["lab", arg(&lab)]),
            (PROJECT_WITHOUT_HOOK, &["factory", "forge", "forge"]),
            (PROJECT, &["lab", "forge", "clones/forge", "make"]),
            (WORKTREE, &["factory", "forge", "t1", "ready"]),
            (WORKTREE, &["lab", "forge", "t1", "ready"]),
        ],
    );
    let outside = world.person();
    for (workspace, repository, hook) in [
        ("factory", &here, Value::Null),
        ("lab", &there, json!("make")),
    ] {
        let info = outside.json(&["project", "info", "forge", "--workspace", workspace]);
        assert_eq!(info["project"]["id"], "forge");
        assert_eq!(info["project"]["repository_path"], arg(repository));
        assert_eq!(info["project"]["setup_hook"], hook);
        assert_eq!(info["managed_worktrees"], 1);
        assert_eq!(
            outside.json(&["worktree", "doctor", "--workspace", workspace]),
            json!({"workspace": workspace, "findings": []})
        );
    }
    let ran = outside.run(&["worktree", "info", "forge", "t1", "--json"]);
    let message = ran.refused_json(1, "ambiguous-workspace");
    assert!(message.contains("factory, lab"), "{message}");

    // Two different Projects are separated as the README says: one Project Link goes, after its Managed
    // Worktrees, and its Repository is added again under a new id.
    let in_lab = world.person().in_directory(&lab);
    in_lab
        .run(&["worktree", "remove", "forge", "t1", "--force"])
        .ok();
    in_lab.run(&["project", "remove", "forge"]).ok();
    in_lab
        .run(&["project", "add", "forge-lab", "clones/forge"])
        .ok();
    assert_eq!(
        outside.json(&["worktree", "info", "forge", "t1"])["worktree"]["workspace"],
        "factory"
    );
    assert_not_migrated(&mut world);
}
