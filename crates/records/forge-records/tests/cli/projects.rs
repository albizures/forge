//! Projects are a Slug and an optional Remote URL in one Workspace: `project add`, `list`,
//! `edit` and `remove`, and how `--project` names one.
use crate::support::{Caller, World, arg};
use serde_json::{Value, json};

/// Workspaces `one` and `two`, each linked from a folder of the same name, and a caller outside
/// both.
fn world() -> (World, Caller) {
    let world = World::new();
    let caller = world.person().in_directory(world.root());
    for id in ["one", "two"] {
        let folder = world.root().join(id);
        std::fs::create_dir_all(&folder).unwrap();
        caller.json(&["workspace", "add", id]);
        caller.json(&["workspace", "link", id, arg(&folder)]);
    }
    (world, caller)
}

#[test]
fn a_project_is_added_with_or_without_a_remote_url_and_listed() {
    let (_world, caller) = world();
    assert_eq!(
        caller.json(&["project", "add", "api", "--workspace", "one"]),
        json!({"reference": "one/api", "workspace": "one", "slug": "api", "remote_url": null,
            "added": true})
    );
    assert_eq!(
        caller.json(&[
            "project",
            "add",
            "web",
            "--remote-url",
            "git@example.test:Web.git ",
            "--workspace",
            "one"
        ]),
        json!({"reference": "one/web", "workspace": "one", "slug": "web",
            "remote_url": "git@example.test:Web.git ", "added": true})
    );
    // The same Slug in another Workspace is another Project, and Remote URLs need not differ.
    caller.json(&[
        "project",
        "add",
        "web",
        "--remote-url",
        "git@example.test:Web.git ",
        "--workspace",
        "two",
    ]);
    assert_eq!(
        caller.json(&["project", "list", "--workspace", "one"]),
        json!({"projects": [
            {"reference": "one/api", "workspace": "one", "slug": "api", "remote_url": null},
            {"reference": "one/web", "workspace": "one", "slug": "web",
                "remote_url": "git@example.test:Web.git "},
        ]})
    );
    assert_eq!(
        caller.run(&["project", "list", "--workspace", "one"]).ok(),
        "one/api\t\none/web\tgit@example.test:Web.git \n"
    );
    assert_eq!(
        caller.json(&["project", "list", "--workspace", "two"])["projects"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let added = caller
        .run(&["project", "add", "cli", "--workspace", "one"])
        .ok();
    assert_eq!(added, "one/cli\n");
}

#[test]
fn a_slug_breaking_the_id_rule_or_taken_in_its_workspace_is_refused() {
    let (_world, caller) = world();
    let long = "a".repeat(65);
    for slug in [
        "-api",
        "_api",
        "a.b",
        "a b",
        "é",
        "",
        long.as_str(),
        "one/api",
    ] {
        let message = caller
            .run(&["project", "add", "--workspace", "one", "--", slug])
            .refused(1, "invalid-id");
        assert!(message.contains("Slug"), "{message}");
    }
    caller.json(&["project", "add", &"a".repeat(64), "--workspace", "one"]);
    caller.json(&[
        "project",
        "add",
        "api",
        "--remote-url",
        "git@example.test:Api.git",
        "--workspace",
        "one",
    ]);
    // The same Slug with other facts is refused, whether the Remote URL differs or is missing.
    for extra in [&["--remote-url", "git@example.test:Other.git"][..], &[]] {
        let mut args = vec!["project", "add", "api", "--workspace", "one"];
        args.extend_from_slice(extra);
        let hint = caller.run(&args).refused(1, "project-exists");
        assert!(hint.contains("forge-records project list"), "{hint}");
        args.push("--json");
        let message = caller.run(&args).refused_json(1, "project-exists");
        assert!(message.contains("one/api"), "{message}");
    }
    assert_eq!(
        caller.json(&["project", "list", "--workspace", "one"])["projects"][1]["remote_url"],
        "git@example.test:Api.git"
    );
}

#[test]
fn an_exact_repeat_of_project_add_changes_nothing() {
    let (_world, caller) = world();
    let url = "git@example.test:Api.git";
    let args = [
        "project",
        "add",
        "api",
        "--remote-url",
        url,
        "--workspace",
        "one",
    ];
    assert_eq!(caller.json(&args)["added"], true);
    assert_eq!(
        caller.json(&args),
        json!({"reference": "one/api", "workspace": "one", "slug": "api", "remote_url": url,
            "added": false})
    );
    assert_eq!(caller.run(&args).ok(), "one/api (already registered)\n");
    // Without a Remote URL, a repeat without one is the same.
    caller.json(&["project", "add", "web", "--workspace", "one"]);
    assert_eq!(
        caller.json(&["project", "add", "web", "--workspace", "one"])["added"],
        false
    );
    assert_eq!(
        caller.json(&["project", "list", "--workspace", "one"])["projects"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    caller
        .run(&["project", "remove", "nope", "--workspace", "one"])
        .refused(1, "project-not-found");
}

#[test]
fn edit_sets_and_clears_the_remote_url_and_never_the_slug() {
    let (_world, caller) = world();
    caller.json(&["project", "add", "api", "--workspace", "one"]);
    let set = caller.json(&[
        "project",
        "edit",
        "api",
        "--remote-url",
        "https://example.test/api",
        "--workspace",
        "one",
    ]);
    assert_eq!(set["remote_url"], "https://example.test/api");
    assert_eq!(set["reference"], "one/api");
    let cleared = caller.json(&["project", "edit", "one/api", "--clear-remote-url"]);
    assert_eq!(cleared["remote_url"], Value::Null);
    assert_eq!(
        caller.json(&["project", "list", "--workspace", "one"])["projects"][0]["remote_url"],
        Value::Null
    );
    assert_eq!(
        caller
            .run(&["project", "edit", "one/api", "--remote-url", "x"])
            .ok(),
        "one/api\tx\n"
    );
    // One of the two is required, both are refused, and there is nothing else to edit.
    for args in [
        &["project", "edit", "one/api"][..],
        &[
            "project",
            "edit",
            "one/api",
            "--remote-url",
            "x",
            "--clear-remote-url",
        ],
        &["project", "edit", "one/api", "--slug", "web"],
    ] {
        caller.run(args).refused(2, "usage");
    }
    caller
        .run(&["project", "edit", "one/web", "--clear-remote-url"])
        .refused(1, "project-not-found");
}

#[test]
fn remove_is_refused_while_a_record_has_the_project_in_its_scope() {
    let (_world, caller) = world();
    for slug in ["api", "web"] {
        caller.json(&["project", "add", slug, "--workspace", "one"]);
    }
    assert_eq!(
        caller.json(&["project", "remove", "one/web"]),
        json!({"reference": "one/web", "removed": true})
    );
    caller
        .run(&["project", "remove", "one/web"])
        .refused(1, "project-not-found");
    let task = caller.json(&[
        "task",
        "open",
        "--body",
        "Scoped",
        "--project",
        "api",
        "--workspace",
        "one",
    ]);
    let id = task["id"].to_string();
    caller.json(&[
        "record",
        "done",
        &id,
        "--message",
        "Done",
        "--workspace",
        "one",
    ]);
    let message = caller
        .run(&["project", "remove", "api", "--workspace", "one"])
        .refused(1, "project-in-use");
    assert!(message.contains(&format!("Record {id}")), "{message}");
    // Nothing was removed, and the Record keeps its Project.
    assert_eq!(
        caller.json(&["record", "show", &id, "--workspace", "one"])["project_scope"]["project_slugs"],
        json!(["one/api"])
    );
    caller.json(&["project", "edit", "one/api", "--clear-remote-url"]);
    caller
        .run(&["project", "remove", "one/api", "--force"])
        .refused(2, "usage");
}

#[test]
fn a_bare_project_is_in_the_selected_workspace_and_never_found_from_the_cwd() {
    let (world, caller) = world();
    caller.json(&["project", "add", "api", "--workspace", "one"]);
    caller.json(&["project", "add", "api", "--workspace", "two"]);
    // A git repository in a linked folder, named like a Project, is still just a folder.
    let folder = world.root().join("one").join("api");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    let inside = caller.clone().in_directory(&folder);
    inside
        .run(&["record", "open", "--body", "No Project"])
        .refused(2, "usage");
    assert_eq!(
        inside.json(&["task", "open", "--body", "No Project", "--no-projects"])["project_scope"]["project_slugs"],
        json!([])
    );
    let open = |caller: &Caller, args: &[&str]| -> Value {
        caller.json(&[&["task", "open", "--body", "Scoped"], args].concat())["project_scope"]
            ["project_slugs"]
            .clone()
    };
    assert_eq!(
        open(&inside, &["--project", "api", "--workspace", "two"]),
        json!(["two/api"])
    );
    assert_eq!(open(&caller, &["--project", "two/api"]), json!(["two/api"]));
    assert_eq!(open(&inside, &["--project", "api"]), json!(["one/api"]));
    caller
        .run(&["task", "open", "--body", "x", "--project", "api"])
        .refused(1, "workspace-selection-required");
    caller
        .run(&[
            "task",
            "open",
            "--body",
            "x",
            "--project",
            "one/api",
            "--workspace",
            "two",
        ])
        .refused(1, "workspace-conflict");
    caller
        .run(&[
            "task",
            "open",
            "--body",
            "x",
            "--project",
            "web",
            "--workspace",
            "one",
        ])
        .refused(1, "project-not-found");
    caller
        .run(&["task", "open", "--body", "x", "--project", "one/a/b"])
        .refused(1, "invalid-project-reference");
    caller
        .run(&["project", "list"])
        .refused(1, "workspace-selection-required");
}
