//! The Update Log names what each entry is about.
use crate::support::Board;
use serde_json::{Value, json};

/// The entries of `record updates` as text, newest first, without their id and time.
fn entries(board: &Board, record: &str) -> Vec<String> {
    let printed = String::from_utf8(board.human(&["record", "updates", record]).stdout).unwrap();
    printed
        .lines()
        .map(|line| line.splitn(4, ' ').nth(3).unwrap().to_owned())
        .collect()
}

#[test]
fn a_comment_entry_names_a_comment_and_never_a_record() {
    let board = Board::new();
    board.task("The Record that has the Comment's number");
    let task = board.task("Commented");
    let added = board.json(&["record", "comment", &task, "--message", "Reproduced"]);
    let comment = added["id"].as_u64().unwrap();
    assert_eq!(comment, 1);
    board.json(&["record", "comment", "delete", &task, "1"]);

    assert_eq!(
        entries(&board, &task),
        [
            "comment-deleted Comment 1",
            "comment-added Comment 1",
            "created"
        ]
    );
    for update in &board.updates(&task)[..2] {
        assert_eq!(update["comment_id"], 1);
        assert_eq!(update["related_record_id"], Value::Null);
    }
    board.stop();
}

#[test]
fn an_entry_about_another_record_names_its_type() {
    let board = Board::new();
    let spec = board.spec("Typed record ids");
    let task = board.under_spec(&spec, "Add the parser");
    let wayfinder = board.open(&[
        "record",
        "open",
        "--type",
        "wayfinder",
        "--body",
        "Find the way",
        "--project",
        "api",
    ]);
    let link = ["--kind", "generated-by", "--to", &wayfinder];
    board.json(&[&["record", "relate", &task][..], &link].concat());
    board.json(&[&["record", "unrelate", &task][..], &link].concat());

    assert_eq!(
        entries(&board, &task),
        [
            format!("relationship-removed wayfinder {wayfinder} (generated-by)"),
            format!("relationship-added wayfinder {wayfinder} (generated-by)"),
            format!("relationship-added spec {spec} (child-of)"),
            "created".to_owned(),
        ]
    );
    assert_eq!(
        entries(&board, &spec),
        [
            format!("relationship-added task {task} (child-of)"),
            "created".to_owned(),
        ]
    );
    let named: Vec<Value> = board
        .updates(&task)
        .iter()
        .map(|update| json!([update["related_record_id"], update["related_record_type"]]))
        .collect();
    let (spec, wayfinder): (u64, u64) = (spec.parse().unwrap(), wayfinder.parse().unwrap());
    assert_eq!(
        named,
        [
            json!([wayfinder, "wayfinder"]),
            json!([wayfinder, "wayfinder"]),
            json!([spec, "spec"]),
            json!([null, null]),
        ]
    );
    board.stop();
}
