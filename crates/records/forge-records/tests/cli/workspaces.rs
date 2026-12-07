//! Workspaces are ids: `workspace add`, `list` and `remove`, and the id rule.
use crate::support::World;
use serde_json::json;

#[test]
fn a_workspace_is_added_by_id_alone_listed_and_removed() {
    let world = World::new();
    let person = world.person();
    assert_eq!(
        person.json(&["workspace", "add", "personal"]),
        json!({"id": "personal", "added": true})
    );
    assert_eq!(
        person.run(&["workspace", "add", "factory"]).ok(),
        "factory\n"
    );
    assert_eq!(
        person.json(&["workspace", "list"]),
        json!({"workspaces": [{"id": "factory"}, {"id": "personal"}]})
    );
    assert_eq!(
        person.run(&["workspace", "list"]).ok(),
        "factory\npersonal\n"
    );
    assert_eq!(
        person.json(&["workspace", "remove", "personal"]),
        json!({"id": "personal", "removed": true})
    );
    assert_eq!(
        person.run(&["workspace", "remove", "factory"]).ok(),
        "Removed factory\n"
    );
    assert_eq!(
        person.json(&["workspace", "list"]),
        json!({"workspaces": []})
    );
    person
        .run(&["workspace", "remove", "factory"])
        .refused(1, "unknown-workspace");
}

#[test]
fn an_exact_repeat_of_workspace_add_changes_nothing() {
    let world = World::new();
    let person = world.person();
    assert_eq!(
        person.json(&["workspace", "add", "personal"]),
        json!({"id": "personal", "added": true})
    );
    assert_eq!(
        person.json(&["workspace", "add", "personal"]),
        json!({"id": "personal", "added": false})
    );
    assert_eq!(
        person.run(&["workspace", "add", "personal"]).ok(),
        "personal (already registered)\n"
    );
    assert_eq!(
        person.json(&["workspace", "list"]),
        json!({"workspaces": [{"id": "personal"}]})
    );
    // A remove cannot tell a resend from a typo, so an unknown id stays refused.
    person
        .run(&["workspace", "remove", "persona"])
        .refused(1, "unknown-workspace");
}

#[test]
fn an_id_breaking_the_rule_or_taken_is_refused() {
    let world = World::new();
    let person = world.person();
    let long = "a".repeat(65);
    for id in ["-a", "_a", "a.b", "a/b", "a b", "é", "", long.as_str()] {
        let message = person
            .run(&["workspace", "add", "--", id])
            .refused(1, "invalid-id");
        assert!(message.contains("Workspace Id"), "{message}");
    }
    person.json(&["workspace", "add", &"a".repeat(64)]);
    // Display names and roots are gone, and so are `show` and `rename`.
    for args in [
        &["workspace", "add", "other", "--root", "/"][..],
        &["workspace", "add", "other", "--name", "Other"],
        &["workspace", "show"],
        &["workspace", "rename", "personal", "Other"],
    ] {
        person.run(args).refused(2, "usage");
    }
}

#[test]
fn removal_takes_the_projects_and_is_refused_while_a_record_belongs_to_the_workspace() {
    let world = World::new();
    let person = world.person();
    person.json(&["workspace", "add", "empty"]);
    person.json(&["project", "add", "api", "--workspace", "empty"]);
    person.json(&["workspace", "remove", "empty"]);
    person.json(&["workspace", "add", "empty"]);
    assert_eq!(
        person.json(&["project", "list", "--workspace", "empty"]),
        json!({"projects": []})
    );

    person.json(&["workspace", "add", "busy"]);
    person.json(&["project", "add", "api", "--workspace", "busy"]);
    let task =
        person.json(&["task", "open", "--body", "Kept", "--project", "busy/api"])["id"].to_string();
    person.json(&[
        "record",
        "done",
        &task,
        "--message",
        "Kept anyway",
        "--workspace",
        "busy",
    ]);
    let message = person
        .run(&["workspace", "remove", "busy"])
        .refused(1, "workspace-in-use");
    assert!(message.contains("busy"), "{message}");
    person
        .run(&["workspace", "remove", "busy", "--force"])
        .refused(2, "usage");
    // Nothing was removed.
    assert_eq!(
        person.json(&["record", "show", &task, "--workspace", "busy"])["project_scope"]["project_slugs"],
        json!(["busy/api"])
    );
}

#[test]
fn an_id_given_twice_must_agree() {
    let world = World::new();
    let person = world.person();
    person.json(&["workspace", "add", "one"]);
    person
        .run(&["workspace", "remove", "one", "--workspace", "two"])
        .refused(1, "workspace-conflict");
}
