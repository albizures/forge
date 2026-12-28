//! The Update Log names what each entry is about.
use crate::support::Board;
use serde_json::Value;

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
