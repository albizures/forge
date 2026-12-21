//! Project Scope on the command line: every command that opens a Record by scope asks for it, and
//! `record list` and `ready` filter by it.
use crate::support::{Board, Ran};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// The types opened with a scope of the caller's choosing.
// Changed by "How do the CLI and RPC open and show custom types?" (issue 08): one `record open
// --type` opens every type.
const OPENING: [&str; 4] = ["generic", "task", "wayfinder", "initiative"];

impl Board {
    /// The ids `record list` answers with these flags.
    fn listed(&self, flags: &[&str]) -> BTreeSet<String> {
        let list = self.json(&[&["record", "list"], flags].concat());
        ids(list["records"].as_array().unwrap().iter())
    }

    /// The ids `ready` answers with these flags.
    fn ready_ids(&self, flags: &[&str]) -> BTreeSet<String> {
        let ready = self.json(&[&["ready"], flags].concat());
        let entries = ready["records"].as_array().unwrap();
        ids(entries.iter().map(|entry| &entry["record"]))
    }

    fn scope_of(&self, record: &str) -> Value {
        self.show(record)["project_scope"].clone()
    }
}

fn ids<'a>(records: impl Iterator<Item = &'a Value>) -> BTreeSet<String> {
    records.map(|record| record["id"].to_string()).collect()
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn opening_by_scope_requires_a_project_or_no_projects_and_never_both() {
    let board = Board::new();
    for kind in OPENING {
        let open = ["record", "open", "--type", kind, "--body", "Work"];
        let message = Ran::from(board.forge(&open)).refused_json(2, "usage");
        for said in ["--project", "--no-projects", "forge-workspaces here"] {
            assert!(message.contains(said), "{kind}: {message}");
        }
        let message = Ran::from(board.human(&open)).refused(2, "usage");
        assert!(message.contains("forge-workspaces here"), "{message}");

        let both = [&open[..], &["--project", "api", "--no-projects"]].concat();
        Ran::from(board.forge(&both)).refused_json(2, "usage");

        let scoped = board.open(&[&open[..], &["--project", "api"]].concat());
        assert_eq!(board.scope_of(&scoped), json!(["api"]), "{kind}");
        let projectless = board.open(&[&open[..], &["--no-projects"]].concat());
        assert_eq!(board.scope_of(&projectless), json!([]), "{kind}");
    }
    assert_eq!(board.listed(&[]).len(), 2 * OPENING.len());
    board.stop();
}

#[test]
fn a_task_takes_at_most_one_project_and_a_spec_exactly_one() {
    let board = Board::new();
    board.json(&["project", "add", "web"]);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): the CLI no
    // longer knows each type's Project Count, so the daemon refuses it with `project-count`.
    for kind in ["task", "spec"] {
        Ran::from(board.forge(&[
            "record",
            "open",
            "--type",
            kind,
            "--body",
            "Work",
            "--project",
            "api",
            "--project",
            "web",
        ]))
        .refused_json(1, "project-count");
    }
    let open = ["record", "open", "--type", "spec", "--body", "Plan"];
    Ran::from(board.forge(&open)).refused_json(2, "usage");
    let none = [&open[..], &["--no-projects"]].concat();
    Ran::from(board.forge(&none)).refused_json(1, "project-count");
    board.stop();
}

#[test]
fn an_unregistered_project_is_refused_on_opening_and_on_filtering() {
    let board = Board::new();
    board.task("Work");
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`.
    for command in [
        &["record", "open", "--type", "generic", "--body", "x"][..],
        &["record", "open", "--type", "task", "--body", "x"],
        &["record", "open", "--type", "spec", "--body", "x"],
        &["record", "open", "--type", "wayfinder", "--body", "x"],
        &["record", "open", "--type", "initiative", "--body", "x"],
        &["record", "list"],
        &["ready"],
    ] {
        let named = [command, &["--project", "apy"]].concat();
        let message = Ran::from(board.forge(&named)).refused_json(1, "project-not-found");
        assert!(message.contains("apy"), "{message}");
    }
    assert_eq!(board.listed(&[]).len(), 1);
    board.stop();
}

#[test]
fn record_list_filters_by_project_or_to_projectless_records_with_its_other_flags() {
    let board = Board::new();
    board.json(&["project", "add", "web"]);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`, and a child with `--under`.
    let open = |kind: &str, scope: &[&str]| {
        board.open(&[&["record", "open", "--type", kind, "--body", "Work"], scope].concat())
    };
    let api = open("task", &["--project", "api"]);
    let started = open("task", &["--project", "api"]);
    board.start(&started);
    let web = open("task", &["--project", "web"]);
    let both = open("wayfinder", &["--project", "api", "--project", "web"]);
    let none = open("task", &["--no-projects"]);
    let aim = open("initiative", &["--no-projects"]);

    assert_eq!(
        board.listed(&[]),
        set(&[&api, &started, &web, &both, &none, &aim])
    );
    assert_eq!(
        board.listed(&["--project", "api"]),
        set(&[&api, &started, &both])
    );
    assert_eq!(board.listed(&["--project", "web"]), set(&[&web, &both]));
    assert_eq!(board.listed(&["--no-projects"]), set(&[&none, &aim]));

    assert_eq!(
        board.listed(&["--project", "api", "--type", "task"]),
        set(&[&api, &started])
    );
    assert_eq!(
        board.listed(&["--project", "api", "--type", "task", "--status", "open"]),
        set(&[&api])
    );
    assert_eq!(
        board.listed(&["--no-projects", "--type", "initiative"]),
        set(&[&aim])
    );
    assert_eq!(
        board.listed(&["--no-projects", "--status", "in-progress"]),
        set(&[])
    );
    board.stop();
}

#[test]
fn ready_filters_by_project_or_to_projectless_records_with_its_other_flags() {
    let board = Board::new();
    board.json(&["project", "add", "web"]);
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`, and a child with `--under`.
    let open = |kind: &str, scope: &[&str]| {
        board.open(&[&["record", "open", "--type", kind, "--body", "Work"], scope].concat())
    };
    let api = open("task", &["--project", "api"]);
    let waiting = open("task", &["--project", "api"]);
    board.relate(&waiting, &api);
    let web = open("task", &["--project", "web"]);
    let map = open("wayfinder", &["--project", "api", "--project", "web"]);
    let asked = open("grilling", &["--under", &map]);
    let none = open("task", &["--no-projects"]);
    let aim = open("initiative", &["--no-projects"]);
    // Generic Records are never ready work, filtered or not.
    open("generic", &["--no-projects"]);

    assert_eq!(board.ready_ids(&[]), set(&[&api, &web, &none]));
    assert_eq!(board.ready_ids(&["--project", "api"]), set(&[&api]));
    assert_eq!(board.ready_ids(&["--project", "web"]), set(&[&web]));
    assert_eq!(board.ready_ids(&["--no-projects"]), set(&[&none]));

    assert_eq!(
        board.ready_ids(&["--project", "api", "--blocked"]),
        set(&[&api, &waiting])
    );
    assert_eq!(
        board.ready_ids(&["--project", "web", "--planning", "--include-hitl"]),
        set(&[&web, &map, &asked])
    );
    assert_eq!(
        board.ready_ids(&["--no-projects", "--planning"]),
        set(&[&none, &aim])
    );
    board.stop();
}

#[test]
fn a_filter_takes_one_project_or_no_projects() {
    let board = Board::new();
    board.json(&["project", "add", "web"]);
    for command in [&["record", "list"][..], &["ready"]] {
        for flags in [
            &["--project", "api", "--no-projects"][..],
            &["--project", "api", "--project", "web"],
        ] {
            Ran::from(board.forge(&[command, flags].concat())).refused_json(2, "usage");
        }
    }
    board.stop();
}
