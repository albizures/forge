//! `here`: which Workspace, and which Project in it, the working directory is in.
use crate::support::{World, arg, git, repository};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::PathBuf};

#[test]
fn inside_a_repository_here_reports_the_workspace_and_its_project() {
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "forge", "forge"])
        .ok();
    let expected = json!({
        "workspace": {"id": "factory", "root": arg(&root), "source_repository": null},
        "project": {
            "id": "forge",
            "repository": "forge",
            "repository_path": arg(&forge),
        },
    });
    fs::create_dir_all(forge.join("src/deep")).unwrap();
    for directory in [forge.clone(), forge.join("src/deep")] {
        let person = world.person().in_directory(&directory);
        assert_eq!(person.json(&["here"]), expected, "{}", directory.display());
    }
    assert_eq!(
        world
            .person()
            .in_directory(forge.join("src"))
            .run(&["here"])
            .ok(),
        format!(
            "workspace         factory\n\
             root              {}\n\
             source repository none\n\
             project           forge\n\
             repository path   {}\n",
            arg(&root),
            arg(&forge)
        )
    );
}

#[test]
fn inside_a_repository_nested_in_another_projects_here_reports_the_deepest() {
    let world = World::new();
    let root = world.workspace("single");
    repository(&root);
    let engine = repository(&root.join("libs/engine"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "single", "."]).ok();
    person
        .run(&["project", "add", "engine", "libs/engine"])
        .ok();
    fs::create_dir_all(engine.join("src")).unwrap();
    let project = |directory: &std::path::Path| {
        world.person().in_directory(directory).json(&["here"])["project"].clone()
    };
    assert_eq!(
        project(&engine.join("src")),
        json!({
            "id": "engine",
            "repository": "libs/engine",
            "repository_path": arg(&engine),
        })
    );
    // Beside it, the outer Repository holds the directory.
    for directory in [root.clone(), root.join("libs")] {
        assert_eq!(
            project(&directory),
            json!({"id": "single", "repository": ".", "repository_path": arg(&root)}),
        );
    }
}

#[test]
fn inside_a_root_but_outside_every_project_here_reports_only_the_workspace() {
    let world = World::new();
    let root = world.workspace("factory");
    repository(&root.join("forge"));
    fs::create_dir_all(root.join("notes/old")).unwrap();
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();
    let only =
        json!({"workspace": {"id": "factory", "root": arg(&root), "source_repository": null}});
    for directory in [root.clone(), root.join("notes/old")] {
        let person = world.person().in_directory(&directory);
        assert_eq!(person.json(&["here"]), only, "{}", directory.display());
    }
    assert_eq!(
        world
            .person()
            .in_directory(root.join("notes"))
            .run(&["here"])
            .ok(),
        format!(
            "workspace         factory\nroot              {}\nsource repository none\n",
            arg(&root)
        )
    );
}

#[test]
fn inside_the_worktree_root_a_folder_of_no_managed_worktree_is_only_the_workspace() {
    let world = World::new();
    let root = world.workspace("single");
    repository(&root);
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "single", "."])
        .ok();
    let stray = root.join(".forge-workspaces/single/t1");
    fs::create_dir_all(&stray).unwrap();
    for directory in [root.join(".forge-workspaces"), stray] {
        let person = world.person().in_directory(&directory);
        assert_eq!(
            person.json(&["here"]),
            json!({"workspace": {"id": "single", "root": arg(&root), "source_repository": null}}),
            "{}",
            directory.display()
        );
    }
}

#[test]
fn outside_every_root_here_fails_with_not_in_workspace() {
    let world = World::new();
    world.workspace("factory");
    let outside = world.person();
    let work = world.root().join("work");
    assert_eq!(
        outside.run(&["here"]).refused(1, "not-in-workspace"),
        format!(
            "{} is inside no Workspace Root.\nhint: forge-workspaces workspace list\n",
            arg(&work)
        )
    );
    assert_eq!(
        outside
            .run(&["here", "--json"])
            .refused_json(1, "not-in-workspace"),
        format!("{} is inside no Workspace Root.", arg(&work))
    );
    // Naming a Workspace does not put the caller in it.
    outside
        .run(&["here", "--workspace", "factory", "--json"])
        .refused_json(1, "not-in-workspace");
}

#[test]
fn a_directory_reached_through_a_link_is_where_its_real_path_is() {
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "forge", "forge"])
        .ok();
    let link = world.root().join("work/factory-link");
    symlink(&root, &link).unwrap();
    let here = world
        .person()
        .in_directory(link.join("forge"))
        .json(&["here"]);
    assert_eq!(here["workspace"]["root"], arg(&root));
    assert_eq!(here["project"]["id"], "forge");
    assert_eq!(here["project"]["repository_path"], arg(&forge));
    // A link into a root from outside it, too.
    let into = world.root().join("work/forge-link");
    symlink(&forge, &into).unwrap();
    let here = world.person().in_directory(&into).json(&["here"]);
    assert_eq!(here["project"]["id"], "forge");
    // And a link out of a root leads outside it.
    let elsewhere = world.root().join("work/elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, root.join("out")).unwrap();
    world
        .person()
        .in_directory(root.join("out"))
        .run(&["here", "--json"])
        .refused_json(1, "not-in-workspace");
}

#[test]
fn inside_a_managed_worktree_here_reports_it_before_any_repository_holding_it() {
    let world = World::new();
    let root = world.workspace("single");
    repository(&root);
    let engine = repository(&root.join("libs/engine"));
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "single", "."]).ok();
    person
        .run(&["project", "add", "engine", "libs/engine"])
        .ok();
    person
        .run(&[
            "worktree", "create", "engine", "t1", "--branch", "t1", "--base", "main",
        ])
        .ok();
    let worktree = root.join(".forge-workspaces/engine/t1");
    fs::create_dir_all(worktree.join("src/deep")).unwrap();
    let expected = json!({
        "workspace": {"id": "single", "root": arg(&root), "source_repository": null},
        "project": {
            "id": "engine",
            "repository": "libs/engine",
            "repository_path": arg(&engine),
        },
        "worktree": {"id": "t1", "path": arg(&worktree), "state": "ready", "branch": "t1"},
    });
    for directory in [worktree.clone(), worktree.join("src/deep")] {
        let person = world.person().in_directory(&directory);
        assert_eq!(person.json(&["here"]), expected, "{}", directory.display());
    }
    assert_eq!(
        world.person().in_directory(&worktree).run(&["here"]).ok(),
        format!(
            "workspace         single\n\
             root              {}\n\
             source repository none\n\
             project           engine\n\
             repository path   {}\n\
             worktree          t1\n\
             worktree path     {}\n\
             state             ready\n\
             branch            t1\n",
            arg(&root),
            arg(&engine),
            arg(&worktree)
        )
    );
    // Read live: a HEAD detached by hand shows no branch.
    git(&worktree, &["switch", "-q", "--detach"]);
    let person = world.person().in_directory(&worktree);
    assert_eq!(person.json(&["here"])["worktree"]["branch"], Value::Null);
    assert!(
        person
            .run(&["here"])
            .ok()
            .ends_with("branch            (none)\n"),
        "a detached HEAD"
    );
    // A folder beside it that no stored worktree has, and one of an unknown Project.
    let only =
        json!({"workspace": {"id": "single", "root": arg(&root), "source_repository": null}});
    for stray in [
        root.join(".forge-workspaces/engine/t2"),
        root.join(".forge-workspaces/nope/t1"),
        root.join(".forge-workspaces/single/t1"),
    ] {
        fs::create_dir_all(&stray).unwrap();
        let person = world.person().in_directory(&stray);
        assert_eq!(person.json(&["here"]), only, "{}", stray.display());
    }
}

/// A Workspace `factory` with the Projects `factory-workspace` (Repository `workspace`) and
/// `forge` (Repository `forge`). Each Project named in `listing` holds a Root Link List at its
/// Repository's top level.
fn sourced(world: &World, listing: &[&str]) -> (PathBuf, PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let workspace = repository(&root.join("workspace"));
    let forge = repository(&root.join("forge"));
    let person = world.person().in_directory(&root);
    for (id, repository) in [("factory-workspace", &workspace), ("forge", &forge)] {
        if listing.contains(&id) {
            fs::write(repository.join("root-links.json"), "{}").unwrap();
        }
        let relative = repository.file_name().unwrap().to_str().unwrap();
        person.run(&["project", "add", id, relative]).ok();
    }
    (root, workspace, forge)
}

#[test]
fn here_names_the_source_repository_at_the_root_and_inside_a_repository() {
    let world = World::new();
    let (root, workspace, forge) = sourced(&world, &["factory-workspace"]);
    let workspace_part = json!({
        "id": "factory",
        "root": arg(&root),
        "source_repository": {
            "id": "factory-workspace",
            "repository": "workspace",
            "repository_path": arg(&workspace),
        },
    });
    let at_root = world.person().in_directory(&root);
    assert_eq!(
        at_root.json(&["here"]),
        json!({"workspace": workspace_part})
    );
    assert_eq!(
        at_root.run(&["here"]).ok(),
        format!(
            "workspace         factory\n\
             root              {}\n\
             source repository factory-workspace (workspace)\n",
            arg(&root)
        )
    );
    let in_forge = world.person().in_directory(&forge);
    assert_eq!(
        in_forge.json(&["here"]),
        json!({
            "workspace": workspace_part,
            "project": {"id": "forge", "repository": "forge", "repository_path": arg(&forge)},
        })
    );
    assert_eq!(
        in_forge.run(&["here"]).ok(),
        format!(
            "workspace         factory\n\
             root              {}\n\
             source repository factory-workspace (workspace)\n\
             project           forge\n\
             repository path   {}\n",
            arg(&root),
            arg(&forge)
        )
    );
}

#[test]
fn without_a_single_source_repository_here_reports_none_and_does_not_fail() {
    for listing in [&[][..], &["factory-workspace", "forge"][..]] {
        let world = World::new();
        let (root, _, forge) = sourced(&world, listing);
        let workspace_part =
            json!({"id": "factory", "root": arg(&root), "source_repository": null});
        let at_root = world.person().in_directory(&root);
        assert_eq!(
            at_root.json(&["here"]),
            json!({"workspace": workspace_part}),
            "{listing:?}"
        );
        assert_eq!(
            at_root.run(&["here"]).ok(),
            format!(
                "workspace         factory\n\
                 root              {}\n\
                 source repository none\n",
                arg(&root)
            ),
            "{listing:?}"
        );
        let in_forge = world.person().in_directory(&forge);
        assert_eq!(
            in_forge.json(&["here"]),
            json!({
                "workspace": workspace_part,
                "project": {"id": "forge", "repository": "forge", "repository_path": arg(&forge)},
            }),
            "{listing:?}"
        );
        assert_eq!(
            in_forge.run(&["here"]).ok(),
            format!(
                "workspace         factory\n\
                 root              {}\n\
                 source repository none\n\
                 project           forge\n\
                 repository path   {}\n",
                arg(&root),
                arg(&forge)
            ),
            "{listing:?}"
        );
    }
}
