//! Project Links across Workspaces: listing them all, and the others that link a Project.
use crate::support::{Caller, World, arg, repository};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Links a Project in the Workspace Root, with its Repository in a folder of the same name.
fn link(world: &World, root: &Path, project: &str) -> PathBuf {
    let path = repository(&root.join(project));
    let person = world.person().in_directory(root);
    person.run(&["project", "add", project, project]).ok();
    path
}

/// Callers in the Workspace Root, in a Repository in it, and outside every root.
fn anywhere(world: &World, root: &Path) -> [Caller; 3] {
    [
        world.person().in_directory(root),
        world.person().in_directory(root.join("forge")),
        world.person(),
    ]
}

#[test]
fn every_project_link_is_listed_from_any_folder() {
    let world = World::new();
    let factory = world.workspace("factory");
    let lab = world.workspace("lab");
    world.workspace("empty");
    let in_lab = link(&world, &lab, "forge");
    let engine = link(&world, &lab, "engine");
    let in_factory = link(&world, &factory, "forge");
    world
        .person()
        .in_directory(&lab)
        .run(&["project", "edit", "forge", "--setup-hook", "make"])
        .ok();
    std::fs::remove_dir_all(&engine).unwrap();
    for caller in anywhere(&world, &factory) {
        assert_eq!(
            caller.json(&["project", "list", "--all-workspaces"]),
            json!({"projects": [
                {"id": "engine", "workspace": "lab", "repository": "engine",
                 "repository_path": arg(&engine), "setup_hook": null,
                 "facts": ["repository-missing"]},
                {"id": "forge", "workspace": "factory", "repository": "forge",
                 "repository_path": arg(&in_factory), "setup_hook": null, "facts": []},
                {"id": "forge", "workspace": "lab", "repository": "forge",
                 "repository_path": arg(&in_lab), "setup_hook": "make", "facts": []},
            ]})
        );
        assert_eq!(
            caller.run(&["project", "list", "--all-workspaces"]).ok(),
            "PROJECT  WORKSPACE  REPOSITORY  SETUP HOOK  FACTS\n\
             engine   lab        engine      no          repository-missing\n\
             forge    factory    forge       no\n\
             forge    lab        forge       yes\n"
        );
    }
}

#[test]
fn a_machine_without_project_links_says_how_to_add_one() {
    let world = World::new();
    let outside = world.person();
    let list = ["project", "list", "--all-workspaces"];
    assert_eq!(outside.json(&list), json!({"projects": []}));
    assert_eq!(
        outside.run(&list).ok(),
        "no Projects are linked on this machine. Add one with forge-workspaces project add \
         <project-id> [<path>] --workspace <workspace-id>.\n"
    );
}

#[test]
fn all_workspaces_and_one_workspace_together_are_wrong_usage() {
    let world = World::new();
    let factory = world.workspace("factory");
    link(&world, &factory, "forge");
    for caller in anywhere(&world, &factory) {
        // Whether it is this Workspace, another or none.
        for workspace in ["factory", "lab", "_bad"] {
            let list = ["project", "list", "--all-workspaces"];
            let said = caller
                .run(&[&list[..], &["--workspace", workspace, "--json"]].concat())
                .refused_json(2, "usage");
            assert_eq!(
                said,
                "--all-workspaces lists the Projects of every Workspace, so --workspace cannot be \
                 given with it."
            );
        }
        caller
            .run(&[
                "--workspace",
                "factory",
                "project",
                "list",
                "--all-workspaces",
            ])
            .refused(2, "usage");
    }
}

/// Three Workspaces with a Repository `forge` each, where only `lab` and `tools` link it.
fn linked_in_lab_and_tools() -> (World, PathBuf) {
    let world = World::new();
    let factory = world.workspace("factory");
    repository(&factory.join("forge"));
    for workspace in ["tools", "lab"] {
        link(&world, &world.workspace(workspace), "forge");
    }
    (world, factory)
}

#[test]
fn adding_a_project_names_the_other_workspaces_that_link_it() {
    let (world, factory) = linked_in_lab_and_tools();
    let inside = world.person().in_directory(&factory);
    let forge = factory.join("forge");
    let add = ["project", "add", "forge", arg(&forge)];
    let added = inside.json(&add);
    assert_eq!(added["added"], true);
    assert_eq!(added["project"]["workspace"], "factory");
    assert_eq!(added["other_workspaces"], json!(["lab", "tools"]));
    // Repeated, and from outside every root, it says the same.
    let outside = [&add[..], &["--workspace", "factory"]].concat();
    let again = world.person().json(&outside);
    assert_eq!(again["added"], false);
    assert_eq!(again["other_workspaces"], json!(["lab", "tools"]));
    assert_eq!(
        inside.run(&add).ok(),
        "Project forge was already registered in Workspace factory with its Repository at forge\n\
         Other Workspaces that link it: lab, tools\n"
    );
    world
        .person()
        .run(&["project", "remove", "forge", "--workspace", "lab"])
        .ok();
    inside.run(&["project", "remove", "forge"]).ok();
    assert_eq!(
        inside.run(&add).ok(),
        "added Project forge to Workspace factory with its Repository at forge\n\
         Other Workspaces that link it: tools\n"
    );
}

#[test]
fn info_names_the_other_workspaces_that_link_the_project() {
    let (world, factory) = linked_in_lab_and_tools();
    let lab = world.new_root("lab");
    link(&world, &factory, "engine");
    for (caller, extra) in [
        (world.person().in_directory(&lab), &[][..]),
        (world.person(), &["--workspace", "lab"]),
    ] {
        let info = [&["project", "info", "forge"], extra].concat();
        assert_eq!(caller.json(&info)["other_workspaces"], json!(["tools"]));
        assert_eq!(
            caller.run(&info).ok(),
            format!(
                "project            forge\n\
                 workspace          lab\n\
                 repository         forge\n\
                 repository path    {}\n\
                 setup hook         none\n\
                 managed worktrees  0\n\
                 other workspaces   tools\n",
                arg(&lab.join("forge"))
            )
        );
    }
}

#[test]
fn removing_a_project_names_the_workspaces_left_and_tells_the_last_project_link() {
    let (world, factory) = linked_in_lab_and_tools();
    let inside = world.person().in_directory(&factory);
    let outside = world.person();
    inside.run(&["project", "add", "forge", "forge"]).ok();
    assert_eq!(
        inside.json(&["project", "remove", "forge"]),
        json!({"project": "forge", "removed": true, "workspace": "factory",
               "other_workspaces": ["lab", "tools"]})
    );
    assert_eq!(
        outside
            .run(&["project", "remove", "forge", "--workspace", "lab"])
            .ok(),
        "removed Project forge from Workspace lab\n\
         Other Workspaces that link it: tools\n"
    );
    assert_eq!(
        outside.run(&["project", "remove", "forge"]).ok(),
        "removed Project forge from Workspace tools\n\
         That was its last Project Link: no Workspace links it now\n"
    );
    // It is known no more.
    assert_eq!(
        outside.json(&["project", "list", "--all-workspaces"]),
        json!({"projects": []})
    );
    outside
        .run(&["project", "info", "forge", "--json"])
        .refused_json(1, "unknown-project");
    inside.run(&["project", "add", "forge", "forge"]).ok();
    assert_eq!(
        inside.json(&["project", "remove", "forge"])["other_workspaces"],
        json!([])
    );
}
