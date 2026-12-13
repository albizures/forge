//! Registering Projects, listing them and removing them.
use crate::support::World;
use serde_json::json;

#[test]
fn a_project_is_added_and_listed() {
    let world = World::new();
    let person = world.person();
    assert_eq!(
        person.json(&["project", "add", "forge"]),
        json!({"project": {"id": "forge"}})
    );
    assert_eq!(
        person.run(&["project", "add", "a-1_B"]).ok(),
        "added Project a-1_B\n"
    );
    assert_eq!(
        person.json(&["project", "list"]),
        json!({"projects": [{"id": "a-1_B"}, {"id": "forge"}]})
    );
    assert_eq!(person.run(&["project", "list"]).ok(), "a-1_B\nforge\n");
}

#[test]
fn with_no_projects_the_list_says_how_to_add_one() {
    let world = World::new();
    let person = world.person();
    assert_eq!(
        person.run(&["project", "list"]).ok(),
        "no Projects are registered. Add one with forge-memory project add <id>.\n"
    );
    assert_eq!(person.json(&["project", "list"]), json!({"projects": []}));
}

#[test]
fn adding_a_project_again_changes_nothing() {
    let world = World::new();
    let person = world.person();
    let first = person.json(&["project", "add", "forge"]);
    assert_eq!(person.json(&["project", "add", "forge"]), first);
    assert_eq!(
        person.run(&["project", "add", "forge"]).ok(),
        "Project forge was already registered\n"
    );
    assert_eq!(
        person.json(&["project", "list"]),
        json!({"projects": [{"id": "forge"}]})
    );
}

#[test]
fn ids_are_compared_exactly() {
    let world = World::new();
    let person = world.person();
    person.run(&["project", "add", "forge"]).ok();
    person.run(&["project", "add", "Forge"]).ok();
    assert_eq!(person.run(&["project", "list"]).ok(), "Forge\nforge\n");
    person.run(&["project", "remove", "Forge"]).ok();
    assert_eq!(person.run(&["project", "list"]).ok(), "forge\n");
}

#[test]
fn a_project_is_removed_and_can_be_added_again() {
    let world = World::new();
    let person = world.person();
    for id in ["forge", "pixelgen"] {
        person.run(&["project", "add", id]).ok();
    }
    assert_eq!(
        person.json(&["project", "remove", "forge"]),
        json!({"project": "forge", "removed": true})
    );
    assert_eq!(
        person.run(&["project", "remove", "pixelgen"]).ok(),
        "removed Project pixelgen\n"
    );
    assert_eq!(person.json(&["project", "list"]), json!({"projects": []}));
    assert_eq!(
        person.run(&["project", "add", "forge"]).ok(),
        "added Project forge\n"
    );
}

/// No hint to add it: whoever wants it gone has what they want.
#[test]
fn removing_a_project_that_is_not_registered_is_refused() {
    let world = World::new();
    let person = world.person();
    person.run(&["project", "add", "forge"]).ok();
    assert_eq!(
        person
            .run(&["project", "remove", "pixelgen"])
            .refused(1, "unknown-project"),
        "no Project pixelgen is registered in forge-memory.\n"
    );
    assert_eq!(
        person
            .run(&["project", "remove", "pixelgen", "--json"])
            .refused_json(1, "unknown-project"),
        "no Project pixelgen is registered in forge-memory."
    );
    assert_eq!(person.run(&["project", "list"]).ok(), "forge\n");
}

#[test]
fn an_id_that_breaks_the_id_rule_is_refused() {
    let world = World::new();
    let person = world.person();
    let long = "a".repeat(65);
    for command in ["add", "remove"] {
        for id in ["", "_a", "a.b", "a/b", "a b", " a", "a\n", "fórge", &long] {
            let ran = person.run(&["project", command, id, "--json"]);
            let message = ran.refused_json(1, "invalid-id");
            assert!(
                message.ends_with(
                    "is no Project Id: an id has 1 to 64 ASCII letters, digits, '-' and '_', and starts with a letter or digit."
                ),
                "{message}"
            );
        }
        // One that starts with '-' is no id but a flag.
        person.run(&["project", command, "-a"]).refused(2, "usage");
    }
    assert_eq!(person.json(&["project", "list"]), json!({"projects": []}));
    for id in ["a", "9", "F-1_x", &"a".repeat(64)] {
        person.run(&["project", "add", id]).ok();
    }
}
