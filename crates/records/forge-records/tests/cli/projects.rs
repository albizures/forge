//! Projects are a Project Id and an optional Remote URL on the one board: `project add`, `list`,
//! `edit` and `remove`, and how `--project` names one.
use crate::support::{Caller, World};
use serde_json::{Value, json};

fn world() -> (World, Caller) {
    let world = World::new();
    let caller = world.person();
    (world, caller)
}

#[test]
fn a_project_is_added_with_or_without_a_remote_url_and_listed() {
    let (_world, caller) = world();
    let url = "git@example.test:Web.git ";
    assert_eq!(
        caller.json(&["project", "add", "web", "--remote-url", url]),
        json!({"id": "web", "remote_url": url, "added": true})
    );
    assert_eq!(
        caller.json(&["project", "add", "api"]),
        json!({"id": "api", "remote_url": null, "added": true})
    );
    // Remote URLs need not differ.
    assert_eq!(
        caller
            .run(&["project", "add", "web-docs", "--remote-url", url])
            .ok(),
        "web-docs\n"
    );
    assert_eq!(
        caller.json(&["project", "list"]),
        json!({"projects": [
            {"id": "api", "remote_url": null},
            {"id": "web", "remote_url": url},
            {"id": "web-docs", "remote_url": url},
        ]})
    );
    assert_eq!(
        caller.run(&["project", "list"]).ok(),
        format!("api\t\nweb\t{url}\nweb-docs\t{url}\n")
    );
}

#[test]
fn an_id_breaking_the_rule_or_taken_is_refused() {
    let (_world, caller) = world();
    let long = "a".repeat(65);
    for id in [
        "-api",
        "_api",
        "a.b",
        "a b",
        "é",
        "",
        long.as_str(),
        "factory/api",
    ] {
        let message = caller
            .run(&["project", "add", "--", id])
            .refused(1, "invalid-id");
        assert!(
            message.contains("is no Project Id: an id has 1 to 64 ASCII letters"),
            "{message}"
        );
    }
    caller.json(&["project", "add", &"a".repeat(64)]);
    let url = "git@example.test:Api.git";
    caller.json(&["project", "add", "api", "--remote-url", url]);
    // The same id with other facts is refused, whether the Remote URL differs or is missing.
    for extra in [&["--remote-url", "git@example.test:Other.git"][..], &[]] {
        let mut args = [&["project", "add", "api"], extra].concat();
        let hint = caller.run(&args).refused(1, "project-exists");
        assert!(hint.contains("forge-records project list"), "{hint}");
        args.push("--json");
        let message = caller.run(&args).refused_json(1, "project-exists");
        assert!(message.contains("`api`"), "{message}");
    }
    assert_eq!(
        caller.json(&["project", "list"])["projects"][1]["remote_url"],
        url
    );
    // Ids are compared exactly.
    assert_eq!(caller.json(&["project", "add", "API"])["added"], true);
}

#[test]
fn an_exact_repeat_of_project_add_changes_nothing() {
    let (_world, caller) = world();
    let url = "git@example.test:Api.git";
    let args = ["project", "add", "api", "--remote-url", url];
    assert_eq!(caller.json(&args)["added"], true);
    assert_eq!(
        caller.json(&args),
        json!({"id": "api", "remote_url": url, "added": false})
    );
    assert_eq!(caller.run(&args).ok(), "api (already registered)\n");
    // Without a Remote URL, a repeat without one is the same.
    caller.json(&["project", "add", "web"]);
    assert_eq!(caller.json(&["project", "add", "web"])["added"], false);
    let list = caller.json(&["project", "list"]);
    assert_eq!(list["projects"].as_array().unwrap().len(), 2);
}

#[test]
fn edit_sets_and_clears_the_remote_url_and_never_the_id() {
    let (_world, caller) = world();
    caller.json(&["project", "add", "api"]);
    let url = "https://example.test/api";
    assert_eq!(
        caller.json(&["project", "edit", "api", "--remote-url", url]),
        json!({"id": "api", "remote_url": url})
    );
    let cleared = caller.json(&["project", "edit", "api", "--clear-remote-url"]);
    assert_eq!(cleared["remote_url"], Value::Null);
    assert_eq!(
        caller.json(&["project", "list"])["projects"],
        json!([cleared])
    );
    assert_eq!(
        caller
            .run(&["project", "edit", "api", "--remote-url", "x"])
            .ok(),
        "api\tx\n"
    );
    // One of the two is required, both are refused, and there is nothing else to edit.
    for flags in [
        &[][..],
        &["--remote-url", "x", "--clear-remote-url"],
        &["--id", "web"],
    ] {
        caller
            .run(&[&["project", "edit", "api"], flags].concat())
            .refused(2, "usage");
    }
    caller
        .run(&["project", "edit", "web", "--clear-remote-url"])
        .refused(1, "project-not-found");
}

#[test]
fn remove_is_refused_while_a_record_has_the_project_in_its_scope() {
    let (_world, caller) = world();
    for id in ["api", "web", "cli"] {
        caller.json(&["project", "add", id]);
    }
    assert_eq!(
        caller.json(&["project", "remove", "web"]),
        json!({"project": "web", "removed": true})
    );
    assert_eq!(
        caller.run(&["project", "remove", "cli"]).ok(),
        "Removed cli\n"
    );
    caller
        .run(&["project", "remove", "web"])
        .refused(1, "project-not-found");
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`.
    let task = caller.json(&[
        "record",
        "open",
        "--type",
        "task",
        "--body",
        "Scoped",
        "--project",
        "api",
    ]);
    let id = task["id"].to_string();
    caller.json(&["record", "done", &id, "--message", "Done"]);
    let message = caller
        .run(&["project", "remove", "api"])
        .refused(1, "project-in-use");
    assert!(message.contains(&format!("Record {id}")), "{message}");
    // Nothing was removed, and the Record keeps its Project.
    assert_eq!(
        caller.json(&["record", "show", &id])["project_scope"],
        json!(["api"])
    );
    caller
        .run(&["project", "remove", "api", "--force"])
        .refused(2, "usage");
}

#[test]
fn a_project_is_never_found_from_the_current_folder() {
    let (world, caller) = world();
    caller.json(&["project", "add", "api"]);
    // A git repository named like a Project is still just a folder.
    let folder = world.root().join("api");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    let inside = caller.in_directory(&folder);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`.
    let task = ["record", "open", "--type", "task", "--body", "Work"];
    inside.run(&task).refused(2, "usage");
    let open = |scope: &[&str]| inside.json(&[&task[..], scope].concat())["project_scope"].clone();
    assert_eq!(open(&["--no-projects"]), json!([]));
    assert_eq!(open(&["--project", "api"]), json!(["api"]));
}

#[test]
fn a_project_named_twice_in_one_scope_is_refused() {
    let (_world, caller) = world();
    caller.json(&["project", "add", "api"]);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens with
    // `record open --type`.
    for kind in ["generic", "wayfinder", "initiative"] {
        let open = [
            "record",
            "open",
            "--type",
            kind,
            "--body",
            "x",
            "--project",
            "api",
            "--project",
            "api",
        ];
        caller.run(&open).refused(1, "duplicate-project");
    }
}
