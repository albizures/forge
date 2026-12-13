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
fn outside_every_root_a_reference_or_workspace_names_the_workspace() {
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

    // A Project is added from outside the same way.
    let repository = repository(&two.lab.join("new"));
    outside
        .run(&["project", "add", "lab/new", arg(&repository)])
        .ok();

    let ran = outside.run(&["project", "info", "nowhere/forge", "--json"]);
    ran.refused_json(1, "unknown-workspace");
    outside
        .run(&["project", "list", "--workspace", "_bad", "--json"])
        .refused_json(1, "invalid-id");
}

/// Every command that names a Project, whether it reads or writes.
const NAMING_FORGE: [&[&str]; 11] = [
    &["project", "info", "forge"],
    &["project", "edit", "forge", "--clear-setup-hook"],
    &["project", "move", "forge", "forge"],
    &["worktree", "create", "forge", "t9", "--branch", "t9"],
    &["worktree", "recover", "forge", "t9"],
    &["worktree", "info", "forge", "t9"],
    &["worktree", "list", "--project", "forge"],
    &["worktree", "remove", "forge", "t9"],
    &["worktree", "remove", "forge", "t9", "--force"],
    &["worktree", "doctor", "--project", "forge"],
    &["project", "remove", "forge"],
];

#[test]
fn outside_every_root_a_project_of_one_workspace_is_enough() {
    let two = Two::new();
    repository(&two.lab.join("engine"));
    let in_lab = two.world.person().in_directory(&two.lab);
    in_lab.run(&["project", "add", "engine", "engine"]).ok();
    let outside = two.outside();

    assert_eq!(
        reference(&outside, &["project", "info", "engine"]),
        "lab/engine"
    );
    let edited = ["project", "edit", "engine", "--setup-hook", "true"];
    assert_eq!(reference(&outside, &edited), "lab/engine");
    let created = outside
        .run(&[
            "worktree", "create", "engine", "t1", "--branch", "t1", "--base", "main", "--json",
        ])
        .ok();
    let created: Value = serde_json::from_str(&created).unwrap();
    // Its Setup Hook ran, and its success reached the same Project.
    assert_eq!(created["worktree"]["state"], "ready", "{created}");
    assert_eq!(
        created["worktree"]["path"],
        arg(&two.lab.join(".forge-workspaces/engine/t1"))
    );
    assert_eq!(
        outside.json(&["worktree", "info", "engine", "t1"])["worktree"]["project"],
        "lab/engine"
    );
    let listed = outside.json(&["worktree", "list", "--project", "engine"]);
    assert_eq!(listed["workspace"], "lab");
    assert_eq!(listed["worktrees"].as_array().unwrap().len(), 1);
    assert_eq!(
        outside.json(&["worktree", "doctor", "--project", "engine"]),
        json!({"workspace": "lab", "findings": []})
    );
    outside
        .run(&["worktree", "recover", "engine", "t1", "--json"])
        .refused_json(1, "worktree-exists");
    outside
        .run(&["worktree", "remove", "engine", "t1", "--force"])
        .ok();
    repository(&two.lab.join("tools/engine"));
    let moved = outside.json(&[
        "project",
        "move",
        "engine",
        arg(&two.lab.join("tools/engine")),
    ]);
    assert_eq!(moved["project"]["repository"], "tools/engine");
    outside.run(&["project", "remove", "engine"]).ok();
    in_lab
        .run(&["project", "info", "engine", "--json"])
        .refused_json(1, "unknown-project");
}

#[test]
fn outside_every_root_a_project_of_several_workspaces_needs_one_named() {
    let two = Two::new();
    // A Workspace without the Project is no candidate.
    two.world.workspace("other");
    let outside = two.outside();
    let ran = outside.run(&["project", "info", "forge"]);
    assert_eq!(
        ran.refused(1, "ambiguous-workspace"),
        format!(
            "{} is inside no Workspace Root, and several Workspaces have the Project forge: \
             factory, lab. Choose one with --workspace <workspace-id>.\n\
             hint: forge-workspaces workspace list\n",
            arg(&two.world.root().join("work"))
        )
    );
    for args in NAMING_FORGE {
        let message = outside
            .run(&[args, &["--json"]].concat())
            .refused_json(1, "ambiguous-workspace");
        assert!(message.contains("factory, lab"), "{args:?}: {message}");
    }
    // Nothing was removed or chosen, and naming either one selects it.
    for workspace in ["factory", "lab"] {
        let listed = outside.json(&[
            "worktree",
            "list",
            "--project",
            "forge",
            "--workspace",
            workspace,
        ]);
        assert_eq!(listed, json!({"workspace": workspace, "worktrees": []}));
        let checked = outside.json(&[
            "worktree",
            "doctor",
            "--project",
            "forge",
            "--workspace",
            workspace,
        ]);
        assert_eq!(checked, json!({"workspace": workspace, "findings": []}));
    }
    // With one of them gone, the other is the only one.
    outside
        .run(&["project", "remove", "forge", "--workspace", "factory"])
        .ok();
    assert_eq!(
        reference(&outside, &["project", "info", "forge"]),
        "lab/forge"
    );
}

#[test]
fn outside_every_root_a_project_of_no_workspace_is_unknown() {
    let world = World::new();
    let root = world.workspace("factory");
    let outside = world.person();
    assert_eq!(
        outside
            .run(&["project", "info", "forge"])
            .refused(1, "unknown-project"),
        "no Workspace on this machine has a Project forge.\n\
         hint: forge-workspaces workspace list\n"
    );
    for args in NAMING_FORGE {
        outside
            .run(&[args, &["--json"]].concat())
            .refused_json(1, "unknown-project");
    }
    // Nor does the Workspace named with --workspace have it, whatever others do.
    let lab = world.workspace("lab");
    repository(&lab.join("forge"));
    outside
        .run(&[
            "project",
            "add",
            "forge",
            arg(&lab.join("forge")),
            "--workspace",
            "lab",
        ])
        .ok();
    for args in NAMING_FORGE {
        let message = outside
            .run(&[args, &["--workspace", "factory", "--json"]].concat())
            .refused_json(1, "unknown-project");
        assert_eq!(
            message, "Workspace factory has no Project forge.",
            "{args:?}"
        );
    }
    // Inside a root, only its own Workspace's Projects count, and others are not named.
    let inside = world.person().in_directory(&root);
    for args in NAMING_FORGE {
        let message = inside
            .run(&[args, &["--json"]].concat())
            .refused_json(1, "unknown-project");
        assert_eq!(
            message, "Workspace factory has no Project forge.",
            "{args:?}"
        );
        inside
            .run(&[args, &["--workspace", "lab", "--json"]].concat())
            .refused_json(1, "other-workspace");
    }
    assert_eq!(
        reference(&outside, &["project", "info", "forge"]),
        "lab/forge"
    );
}

#[test]
fn outside_every_root_what_names_no_project_needs_its_workspace() {
    // Even when one Workspace is all there is.
    let world = World::new();
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    let outside = world.person();
    let add = ["project", "add", "forge", arg(&forge)];
    let expected = format!(
        "{} is inside no Workspace Root, so the Workspace must be named: give --workspace \
         <workspace-id>.\nhint: forge-workspaces workspace list\n",
        arg(&world.root().join("work"))
    );
    for args in [
        &add[..],
        &["project", "list"],
        &["worktree", "list"],
        &["worktree", "doctor"],
    ] {
        assert_eq!(
            outside.run(args).refused(1, "no-workspace"),
            expected,
            "{args:?}"
        );
        outside
            .run(&[args, &["--workspace", "factory"]].concat())
            .ok();
    }
    // Adding one that a Workspace has already is no exception.
    assert_eq!(outside.run(&add).refused(1, "no-workspace"), expected);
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
