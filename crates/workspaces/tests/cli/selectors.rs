//! Which Workspace and Project a command means: from the working directory, a Project Id
//! and `--workspace`.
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

/// The Project a command chose, and the Workspace it chose it in.
fn selected(caller: &Caller, args: &[&str]) -> String {
    let project = &caller.json(args)["project"];
    let text = |key: &str| project[key].as_str().unwrap();
    format!("{} in {}", text("id"), text("workspace"))
}

#[test]
fn inside_a_root_a_project_id_means_its_project_also_when_the_workspace_is_named() {
    let two = Two::new();
    let inside = two.in_factory();
    for args in [
        &["project", "info", "forge"][..],
        &["project", "info", "forge", "--workspace", "factory"],
        &["--workspace", "factory", "project", "info", "forge"],
    ] {
        assert_eq!(selected(&inside, args), "forge in factory", "{args:?}");
    }
    let listed = inside.json(&["project", "list", "--workspace", "factory"]);
    assert_eq!(listed["workspace"], "factory");
    // Also from a folder of the root that is no Project's.
    let root = two.world.person().in_directory(&two.factory);
    assert_eq!(
        selected(&root, &["project", "info", "forge"]),
        "forge in factory"
    );
    let lab = two.world.person().in_directory(&two.lab);
    assert_eq!(
        selected(&lab, &["project", "info", "forge"]),
        "forge in lab"
    );
}

#[test]
fn inside_a_root_another_workspace_is_refused() {
    let two = Two::new();
    let inside = two.in_factory();
    let ran = inside.run(&["project", "info", "forge", "--workspace", "lab"]);
    assert_eq!(
        ran.refused(1, "other-workspace"),
        format!(
            "the current directory is inside {}, the root of Workspace factory, and --workspace \
             names Workspace lab. Inside a Workspace Root only its own Workspace can be selected.\n",
            arg(&two.factory)
        )
    );
    for args in [
        &["project", "list", "--workspace", "lab", "--json"][..],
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
        .run(&[
            "project",
            "add",
            "new",
            arg(&lab_repository),
            "--workspace",
            "lab",
            "--json",
        ])
        .refused_json(1, "other-workspace");
}

#[test]
fn outside_every_root_workspace_names_the_workspace() {
    let two = Two::new();
    let outside = two.outside();
    assert_eq!(
        selected(
            &outside,
            &["project", "info", "forge", "--workspace", "lab"]
        ),
        "forge in lab"
    );
    assert_eq!(
        outside.json(&["project", "list", "--workspace", "factory"])["workspace"],
        "factory"
    );

    // A Project is added from outside the same way.
    let repository = repository(&two.lab.join("new"));
    outside
        .run(&[
            "project",
            "add",
            "new",
            arg(&repository),
            "--workspace",
            "lab",
        ])
        .ok();

    let ran = outside.run(&[
        "project",
        "info",
        "forge",
        "--workspace",
        "nowhere",
        "--json",
    ]);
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
        selected(&outside, &["project", "info", "engine"]),
        "engine in lab"
    );
    let edited = ["project", "edit", "engine", "--setup-hook", "true"];
    assert_eq!(selected(&outside, &edited), "engine in lab");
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
        outside.json(&["worktree", "info", "engine", "t1"])["worktree"]["workspace"],
        "lab"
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
             hint: forge-workspaces project list --all-workspaces\n",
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
        selected(&outside, &["project", "info", "forge"]),
        "forge in lab"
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
         hint: forge-workspaces project list --all-workspaces\n"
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
        selected(&outside, &["project", "info", "forge"]),
        "forge in lab"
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
fn a_workspace_and_slug_is_no_project_id() {
    let two = Two::new();
    let expected = "\"factory/forge\" is no Project Id: an id has 1 to 64 ASCII letters, digits, \
                    '-' and '_', and starts with a letter or digit. Name the Workspace apart: \
                    forge --workspace factory.";
    for caller in [two.outside(), two.in_factory()] {
        for args in NAMING_FORGE {
            let args = args.iter().map(|word| match *word {
                "forge" => "factory/forge",
                word => word,
            });
            let args: Vec<&str> = args.chain(["--json"]).collect();
            assert_eq!(
                caller.run(&args).refused_json(1, "invalid-id"),
                expected,
                "{args:?}"
            );
        }
        let ran = caller.run(&["project", "add", "factory/new", ".", "--json"]);
        let message = ran.refused_json(1, "invalid-id");
        assert!(message.ends_with("new --workspace factory."), "{message}");
        // One that could not be a Workspace and a Project has nothing to suggest.
        let ran = caller.run(&["project", "info", "a/b/c", "--json"]);
        let message = ran.refused_json(1, "invalid-id");
        assert!(message.ends_with("a letter or digit."), "{message}");
    }
}

#[test]
fn a_directory_reached_through_a_link_selects_like_its_real_path() {
    let two = Two::new();
    let link = two.world.root().join("work/factory-link");
    symlink(&two.factory, &link).unwrap();
    let linked = two.world.person().in_directory(link.join("forge"));
    assert_eq!(
        selected(&linked, &["project", "info", "forge"]),
        "forge in factory"
    );
    linked
        .run(&["project", "info", "forge", "--workspace", "lab", "--json"])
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
            "id": "tools", "workspace": "factory",
            "repository": "tools", "repository_path": arg(&two.factory.join("tools")),
            "setup_hook": null, "facts": [],
        })
    );
}

#[test]
fn one_project_linked_in_two_workspaces_has_its_own_parts_in_each() {
    let two = Two::new();
    let outside = two.outside();
    let in_workspace = |workspace: &str, args: &[&str]| {
        outside.json(&[args, &["--workspace", workspace]].concat())
    };
    in_workspace("lab", &["project", "edit", "forge", "--setup-hook", "true"]);
    for (workspace, root) in [("factory", &two.factory), ("lab", &two.lab)] {
        let create = [
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
        ];
        let created = in_workspace(workspace, &create);
        let worktree = &created["worktree"];
        assert_eq!(worktree["project"], "forge");
        assert_eq!(worktree["workspace"], workspace);
        assert_eq!(worktree["state"], "ready");
        assert_eq!(
            worktree["path"],
            arg(&root.join(".forge-workspaces/forge/t1"))
        );
        let info = in_workspace(workspace, &["project", "info", "forge"]);
        assert_eq!(info["project"]["repository_path"], arg(&root.join("forge")));
        assert_eq!(info["managed_worktrees"], 1);
    }
    let hook = |workspace| {
        in_workspace(workspace, &["project", "info", "forge"])["project"]["setup_hook"].clone()
    };
    assert_eq!((hook("factory"), hook("lab")), (Value::Null, json!("true")));
    // Removing one Project Link, after its Managed Worktree, leaves the other.
    in_workspace("factory", &["worktree", "remove", "forge", "t1", "--force"]);
    in_workspace("factory", &["project", "remove", "forge"]);
    let left = outside.json(&["worktree", "info", "forge", "t1"]);
    assert_eq!(left["worktree"]["workspace"], "lab");
}

/// A command that failure hints and findings name runs as printed from outside every root, also
/// when the Project is linked in several Workspaces.
#[test]
fn suggested_commands_name_the_workspace() {
    let two = Two::new();
    let outside = two.outside();
    let ran = outside.run(&["worktree", "info", "forge", "t1", "--workspace", "lab"]);
    let message = ran.refused(1, "unknown-worktree");
    let hint = message.split("hint: forge-workspaces ").nth(1).unwrap();
    let words: Vec<&str> = hint.split_whitespace().collect();
    assert_eq!(outside.json(&words)["workspace"], "lab");
}

/// The caller ran its create when one Workspace linked the Project. Another linking it while the
/// hook runs does not make the hook's success ambiguous.
#[test]
fn a_second_link_made_while_a_setup_hook_runs_does_not_stop_it() {
    let world = World::new();
    let factory = world.workspace("factory");
    let lab = world.workspace("lab");
    repository(&factory.join("forge"));
    repository(&lab.join("forge"));
    let outside = world.person();
    let hook = format!(
        "cd / && '{}' project add forge '{}' --workspace lab",
        env!("CARGO_BIN_EXE_forge-workspaces"),
        arg(&lab.join("forge"))
    );
    outside
        .run(&[
            "project",
            "add",
            "forge",
            arg(&factory.join("forge")),
            "--workspace",
            "factory",
            "--setup-hook",
            &hook,
        ])
        .ok();
    let (created, _) = outside
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "t1", "--base", "main", "--json",
        ])
        .succeeded();
    let created: Value = serde_json::from_str(&created).unwrap();
    assert_eq!(created["worktree"]["state"], "ready", "{created}");
    assert_eq!(created["worktree"]["workspace"], "factory");
    outside
        .run(&["project", "info", "forge", "--json"])
        .refused_json(1, "ambiguous-workspace");
}
