//! Which Workspace and Project a command means: from the working directory, a bare Slug, a
//! Project Reference and `--workspace`.
use crate::support::{Caller, World, arg, repository};
use serde_json::{Value, json};
use std::{os::unix::fs::symlink, path::PathBuf};

/// Two Workspaces, each with a Project `forge`, and the Operator outside both.
struct Two {
    world: World,
    factory: PathBuf,
    lab: PathBuf,
}

impl Two {
    fn new() -> Self {
        let world = World::new();
        let factory = world.workspace("factory");
        let lab = world.workspace("lab");
        for root in [&factory, &lab] {
            repository(&root.join("forge"));
            world
                .person()
                .in_directory(root)
                .run(&["project", "add", "forge", "forge"])
                .ok();
        }
        Self {
            world,
            factory,
            lab,
        }
    }

    fn outside(&self) -> Caller {
        self.world.person()
    }

    fn in_factory(&self) -> Caller {
        self.world.person().in_directory(self.factory.join("forge"))
    }
}

fn reference(caller: &Caller, args: &[&str]) -> Value {
    caller.json(args)["project"]["reference"].clone()
}

#[test]
fn inside_a_root_a_slug_a_reference_or_workspace_naming_it_select_its_project() {
    let two = Two::new();
    let inside = two.in_factory();
    for args in [
        &["project", "info", "forge"][..],
        &["project", "info", "factory/forge"],
        &["project", "info", "forge", "--workspace", "factory"],
        &["--workspace", "factory", "project", "info", "factory/forge"],
    ] {
        assert_eq!(reference(&inside, args), "factory/forge", "{args:?}");
    }
    let listed = inside.json(&["project", "list", "--workspace", "factory"]);
    assert_eq!(listed["workspace"], "factory");
    // Also from a folder of the root that is no Project's.
    let root = two.world.person().in_directory(&two.factory);
    assert_eq!(
        reference(&root, &["project", "info", "forge"]),
        "factory/forge"
    );
    let lab = two.world.person().in_directory(&two.lab);
    assert_eq!(reference(&lab, &["project", "info", "forge"]), "lab/forge");
}

#[test]
fn inside_a_root_another_workspace_is_refused() {
    let two = Two::new();
    let inside = two.in_factory();
    let ran = inside.run(&["project", "info", "lab/forge"]);
    assert_eq!(
        ran.refused(1, "other-workspace"),
        format!(
            "the current directory is inside {}, the root of Workspace factory, and the Project \
             Reference lab/forge names Workspace lab. Inside a Workspace Root only its own \
             Workspace can be selected.\n",
            arg(&two.factory)
        )
    );
    for args in [
        &["project", "info", "forge", "--workspace", "lab", "--json"][..],
        &["project", "list", "--workspace", "lab", "--json"],
        &[
            "project",
            "edit",
            "forge",
            "--workspace",
            "lab",
            "--clear-setup-hook",
            "--json",
        ],
        // Not even one that is not registered.
        &["project", "list", "--workspace", "nowhere", "--json"],
    ] {
        let message = inside.run(args).refused_json(1, "other-workspace");
        assert!(message.contains("--workspace"), "{message}");
    }
    // Nor can a Project be added there.
    let lab_repository = repository(&two.lab.join("new"));
    inside
        .run(&["project", "add", "lab/new", arg(&lab_repository), "--json"])
        .refused_json(1, "other-workspace");
}

#[test]
fn outside_every_root_a_reference_or_workspace_is_required() {
    let two = Two::new();
    let outside = two.outside();
    assert_eq!(
        reference(&outside, &["project", "info", "lab/forge"]),
        "lab/forge"
    );
    assert_eq!(
        reference(
            &outside,
            &["project", "info", "forge", "--workspace", "lab"]
        ),
        "lab/forge"
    );
    assert_eq!(
        outside.json(&["project", "list", "--workspace", "factory"])["workspace"],
        "factory"
    );

    let work = two.world.root().join("work");
    let ran = outside.run(&["project", "info", "forge"]);
    assert_eq!(
        ran.refused(1, "no-workspace"),
        format!(
            "{} is inside no Workspace Root, so the Slug forge needs its Workspace: give a \
             Project Reference <workspace-id>/forge or --workspace <workspace-id>.\n\
             hint: forge-workspaces workspace list\n",
            arg(&work)
        )
    );
    let message = outside
        .run(&["project", "list", "--json"])
        .refused_json(1, "no-workspace");
    assert!(message.contains("--workspace <workspace-id>"), "{message}");
    // A Project is added from outside the same way.
    let repository = repository(&two.lab.join("new"));
    outside
        .run(&["project", "add", "new", arg(&repository), "--json"])
        .refused_json(1, "no-workspace");
    outside
        .run(&["project", "add", "lab/new", arg(&repository)])
        .ok();

    let ran = outside.run(&["project", "info", "nowhere/forge", "--json"]);
    ran.refused_json(1, "unknown-workspace");
    outside
        .run(&["project", "list", "--workspace", "_bad", "--json"])
        .refused_json(1, "invalid-id");
}

#[test]
fn a_workspace_and_a_reference_that_disagree_are_refused() {
    let two = Two::new();
    for caller in [two.outside(), two.in_factory()] {
        let ran = caller.run(&["project", "info", "lab/forge", "--workspace", "factory"]);
        assert_eq!(
            ran.refused(1, "selector-conflict"),
            "--workspace factory and the Project Reference lab/forge name different Workspaces.\n"
        );
    }
}

#[test]
fn a_directory_reached_through_a_link_selects_like_its_real_path() {
    let two = Two::new();
    let link = two.world.root().join("work/factory-link");
    symlink(&two.factory, &link).unwrap();
    let linked = two.world.person().in_directory(link.join("forge"));
    assert_eq!(
        reference(&linked, &["project", "info", "forge"]),
        "factory/forge"
    );
    linked
        .run(&["project", "info", "lab/forge", "--json"])
        .refused_json(1, "other-workspace");
    // A Project added from there gets the real path.
    repository(&two.factory.join("tools"));
    let added = two
        .world
        .person()
        .in_directory(link.join("tools"))
        .json(&["project", "add", "tools"]);
    assert_eq!(
        added["project"],
        json!({
            "reference": "factory/tools", "workspace": "factory", "slug": "tools",
            "repository": "tools", "repository_path": arg(&two.factory.join("tools")),
            "setup_hook": null, "facts": [],
        })
    );
}
