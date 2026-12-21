//! A Record's id is enough: every command that names Records by id runs from any folder, whatever
//! that folder holds.
use crate::support::{Caller, World};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

/// Projects `api`, `web` and `cli`, and two callers: one in an ordinary folder and one below a
/// leftover marker that was never valid.
struct Board {
    _world: World,
    anywhere: Caller,
    broken: Caller,
}

impl Board {
    fn new() -> Self {
        let world = World::new();
        let folder = |name: &str| -> PathBuf {
            let folder = world.root().join(name);
            fs::create_dir(&folder).unwrap();
            folder
        };
        let anywhere = world.person().in_directory(folder("anywhere"));
        for project in ["api", "web", "cli"] {
            anywhere.json(&["project", "add", project]);
        }
        let broken = folder("broken");
        fs::write(broken.join(".forge-records"), "nonsense").unwrap();
        Self {
            broken: world.person().in_directory(broken),
            anywhere,
            _world: world,
        }
    }

    fn callers(&self) -> [&Caller; 2] {
        [&self.anywhere, &self.broken]
    }

    fn open(&self, args: &[&str]) -> String {
        id(&self.anywhere.json(args))
    }

    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`.
    fn task(&self) -> String {
        self.open(&[
            "record",
            "open",
            "--type",
            "task",
            "--body",
            "Work",
            "--project",
            "api",
        ])
    }
}

fn id(answer: &Value) -> String {
    answer["id"].as_u64().unwrap().to_string()
}

#[test]
fn every_command_on_a_record_runs_from_any_folder() {
    let board = Board::new();
    for caller in board.callers() {
        let task = board.task();
        let other = board.task();
        assert_eq!(id(&caller.json(&["record", "show", &task])), task);
        caller.json(&["record", "edit", &task, "--body", "Edited"]);

        let link = |verb: &str| {
            caller.json(&["record", verb, &task, "--kind", "waits-for", "--to", &other])
        };
        assert_eq!(link("relate")["relationships"].as_array().unwrap().len(), 1);
        assert_eq!(link("unrelate")["relationships"], json!([]));

        let comment = id(&caller.json(&["record", "comment", &task, "--message", "Mine"]));
        let comments = caller.json(&["record", "comments", &task]);
        assert_eq!(comments["comments"][0]["body"], "Mine");
        caller.json(&["record", "comment", "delete", &task, &comment]);

        let check = id(&caller.json(&[
            "record",
            "check",
            "add",
            &task,
            "--name",
            "Review",
            "--verdict",
            "pass",
            "--message",
            "Read it",
        ]));
        let checks = caller.json(&["record", "check", "list", &task]);
        assert_eq!(checks.as_array().unwrap().len(), 1);
        caller.json(&["record", "check", "delete", &check]);

        let finding =
            id(&caller.json(&["record", "finding", "raise", &task, "--message", "Broken"]));
        for verb in ["resolve", "reopen", "resolve"] {
            caller.json(&["record", "finding", verb, &finding, "--message", "Because"]);
        }
        let findings = caller.json(&["record", "finding", "list", &task]);
        assert_eq!(findings.as_array().unwrap().len(), 1);

        let set = caller.json(&["checkout", "set", &task]);
        assert_eq!(
            set["checkout"]["path"],
            json!(caller.directory().canonicalize().unwrap())
        );
        caller.json(&["checkout", "clear", &task]);

        caller.json(&["record", "start", &task]);
        caller.json(&["record", "done", &task, "--message", "Shipped"]);
        let reopened = caller.json(&["record", "reopen", &task, "--message", "Reverted"]);
        assert_eq!(reopened["status"], "open");
        let updates = caller.json(&["record", "updates", &task]);
        assert_eq!(updates["updates"][0]["kind"], "reopened");
    }
}

// Changed by "How do the CLI and RPC open and show custom types?" (issue 08): a child opens with
// `record open --type X --under ID`.
#[test]
fn opening_under_a_parent_inherits_or_selects_its_projects() {
    let board = Board::new();
    let plan = [
        "record",
        "open",
        "--type",
        "spec",
        "--body",
        "Plan",
        "--project",
        "api",
    ];
    let spec = board.open(&plan);
    let map = board.open(&[
        "record",
        "open",
        "--type",
        "wayfinder",
        "--body",
        "Map",
        "--project",
        "api",
        "--project",
        "web",
    ]);
    let under = |record_type: &'static str, parent: &str| {
        [
            "record",
            "open",
            "--type",
            record_type,
            "--under",
            parent,
            "--body",
            "x",
        ]
        .map(str::to_owned)
    };
    for caller in board.callers() {
        let scope = |args: &[String]| {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            caller.json(&args)["project_scope"].clone()
        };
        assert_eq!(scope(&under("task", &spec)), json!(["api"]));
        let task = under("task", &map);
        let ask = under("grilling", &map);
        assert_eq!(scope(&ask), json!(["api", "web"]));
        for open in [&task, &ask] {
            let open = [&open[..], &["--project".to_owned(), "web".to_owned()]].concat();
            assert_eq!(scope(&open), json!(["web"]));
        }
        for open in [&task, &ask] {
            for (project, word) in [("cli", "scope-mismatch"), ("nowhere", "project-not-found")] {
                let mut args: Vec<&str> = open.iter().map(String::as_str).collect();
                args.extend(["--project", project]);
                caller.run(&args).refused(1, word);
            }
        }
    }
    for record_type in ["task", "grilling"] {
        let open = under(record_type, "999");
        let args: Vec<&str> = open.iter().map(String::as_str).collect();
        board.broken.run(&args).refused(1, "record-not-found");
    }
}
