//! A Relationship names both its Records: their types, and the title of the one at the other end.
use crate::support::Board;
use serde_json::{Value, json};

impl Board {
    /// The Relationship lines a command prints for people.
    #[track_caller]
    fn relationship_lines(&self, args: &[&str]) -> Vec<String> {
        self.caller()
            .run(args)
            .ok()
            .lines()
            .filter(|line| line.starts_with("Relationship "))
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn every_command_that_prints_a_link_names_both_types_and_the_other_ends_title() {
    let board = Board::new();
    let spec = board.spec("# Typed record ids\n\nWhy.");
    let task = board.under_spec(&spec, "# Add the parser\n\nHow.");
    let from_task = format!("Relationship child-of task {task} -> spec {spec} (Typed record ids)");
    let from_spec = format!("Relationship child-of task {task} (Add the parser) -> spec {spec}");

    assert_eq!(
        board.relationship_lines(&["record", "show", &task]),
        [from_task.as_str()]
    );
    assert_eq!(
        board.relationship_lines(&["record", "show", &spec]),
        [from_spec.as_str()]
    );
    // Newest first: the Task, then the Spec.
    assert_eq!(
        board.relationship_lines(&["record", "list"]),
        [from_task.as_str(), from_spec.as_str()]
    );
    for (args, line) in [
        (vec!["record", "start", &spec], &from_spec),
        (vec!["record", "start", &task], &from_task),
        (
            vec!["record", "reopen", &task, "--message", "Wait"],
            &from_task,
        ),
        (
            vec!["record", "edit", &task, "--body", "# Add the parser"],
            &from_task,
        ),
        (
            vec!["record", "done", &task, "--message", "Built"],
            &from_task,
        ),
    ] {
        assert_eq!(board.relationship_lines(&args), [line.as_str()], "{args:?}");
    }

    let (first, second) = (board.task("# First"), board.task("# Second"));
    assert_eq!(
        board.relationship_lines(&[
            "record",
            "relate",
            &second,
            "--kind",
            "waits-for",
            "--to",
            &first,
        ]),
        [format!(
            "Relationship waits-for task {second} -> task {first} (First)"
        )]
    );
    board.stop();
}

#[test]
fn a_link_in_json_has_the_type_and_title_of_both_ends() {
    let board = Board::new();
    let spec = board.spec("# Typed record ids\n\nWhy.");
    let task = board.under_spec(&spec, "# Add the parser\n\nHow.");
    let id = |record: &str| record.parse::<u64>().unwrap();
    let link = json!([{
        "kind": "child-of",
        "behaviour": "tree",
        "from_id": id(&task),
        "from_type": "task",
        "from_title": "Add the parser",
        "to_id": id(&spec),
        "to_type": "spec",
        "to_title": "Typed record ids",
    }]);
    for record in [&task, &spec] {
        assert_eq!(board.show(record)["relationships"], link);
    }
    for listed in board.json(&["record", "list"])["records"]
        .as_array()
        .unwrap()
    {
        assert_eq!(listed["relationships"], link);
    }
    let ready = board.json(&["ready", "--planning"]);
    assert_eq!(ready["records"][0]["record"]["relationships"], link);
    board.stop();
}

#[test]
fn a_title_is_the_first_line_of_the_body_with_text_beyond_its_heading_marks() {
    let board = Board::new();
    let spec = board.spec("# Plan");
    let task = board.under_spec(&spec, "Work");
    for (body, title) in [
        ("# Add the parser\n\nMore.", "Add the parser"),
        ("### Add the parser ###\nMore.", "Add the parser"),
        ("Add the parser\nMore.", "Add the parser"),
        ("\n  \n\n## Add the parser\nMore.", "Add the parser"),
        ("#\n\n##  \nAdd the parser", "Add the parser"),
        // Not heading marks: no space sets them apart from the text.
        ("#123 in C#\nMore.", "#123 in C#"),
        ("# Port it to C#", "Port it to C#"),
        ("#\n## ##\n\n###", ""),
    ] {
        board.json(&["record", "edit", &task, "--body", body]);

        let shown = board.show(&spec);
        assert_eq!(
            shown["relationships"][0]["from_title"],
            Value::from(title),
            "{body:?}"
        );
        let named = if title.is_empty() {
            format!("task {task}")
        } else {
            format!("task {task} ({title})")
        };
        assert_eq!(
            board.relationship_lines(&["record", "show", &spec]),
            [format!("Relationship child-of {named} -> spec {spec}")],
            "{body:?}"
        );
    }
    let long = "word ".repeat(100);
    board.json(&["record", "edit", &task, "--body", &long]);
    assert_eq!(
        board.show(&spec)["relationships"][0]["from_title"],
        long.trim_end(),
        "a title is not cut"
    );
    board.stop();
}
