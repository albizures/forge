//! Registering Projects, listing them and removing them.
use crate::support::{TestClock, World};
use serde_json::json;
use std::time::Duration;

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
fn a_project_that_a_memory_names_is_not_removed() {
    let clock = TestClock::new();
    let mut world = World::without_daemon();
    world.start_at(clock.clock());
    let person = world.person();
    for id in ["forge", "pixelgen"] {
        person.run(&["project", "add", id]).ok();
    }
    let add = |summary: &str, scope: &[&str]| {
        person
            .run(&[&["add", "--summary", summary], scope].concat())
            .ok();
    };
    add("a", &["--project", "forge"]);
    add("b", &["--project", "pixelgen", "--project", "forge"]);
    add("c", &["--no-projects"]);
    // Stale ones too.
    clock.advance(Duration::from_hours(31 * 24));
    assert_eq!(
        person
            .run(&["project", "remove", "forge"])
            .refused(1, "project-has-memories"),
        "2 Memories name Project forge in their Project Scope. Edit or remove them first.\n\
         hint: forge-memory list --project forge\n"
    );
    person.run(&["list", "--project", "forge"]).ok();
    person.run(&["remove", "1"]).ok();
    assert_eq!(
        person
            .run(&["project", "remove", "forge", "--json"])
            .refused_json(1, "project-has-memories"),
        "1 Memory names Project forge in its Project Scope. Edit or remove it first."
    );
    person.run(&["edit", "2", "--no-projects"]).ok();
    person.run(&["project", "remove", "forge"]).ok();
    assert_eq!(person.run(&["project", "list"]).ok(), "pixelgen\n");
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
