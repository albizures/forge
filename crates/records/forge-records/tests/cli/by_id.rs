//! A Record's id is enough: every command that names Records by id runs from any folder, with no
//! `--workspace` and no Workspace Marker, and reads none.
use crate::support::{Caller, World, arg};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

/// Workspaces `a` and `b`, each with Projects `api` and `web`, and three callers: one in a folder
/// with no marker above it, one in a folder linked to `b`, and one below a broken marker.
struct Boards {
    world: World,
    anywhere: Caller,
    in_b: Caller,
    broken: Caller,
}

impl Boards {
    fn new() -> Self {
        let world = World::new();
        let folder = |name: &str| -> PathBuf {
            let folder = world.root().join(name);
            fs::create_dir(&folder).unwrap();
            folder
        };
        let anywhere = world.person().in_directory(folder("anywhere"));
        for workspace in ["a", "b"] {
            anywhere.json(&["workspace", "add", workspace]);
            for project in ["api", "web"] {
                anywhere.json(&["project", "add", project, "--workspace", workspace]);
            }
        }
        let linked = folder("linked-to-b");
        anywhere.json(&["workspace", "link", "b", arg(&linked)]);
        let broken = folder("broken");
        fs::write(broken.join(".forge-records"), "nonsense").unwrap();
        Self {
            in_b: world.person().in_directory(linked),
            broken: world.person().in_directory(broken),
            anywhere,
            world,
        }
    }

    fn callers(&self) -> [&Caller; 3] {
        [&self.anywhere, &self.in_b, &self.broken]
    }

    /// Opens a Record in `workspace`.
    fn open(&self, workspace: &str, args: &[&str]) -> String {
        id(&self
            .anywhere
            .json(&[args, &["--workspace", workspace]].concat()))
    }

    fn task(&self, workspace: &str) -> String {
        self.open(
            workspace,
            &["task", "open", "--body", "Work", "--project", "api"],
        )
    }
}

fn id(answer: &Value) -> String {
    answer["id"].as_u64().unwrap().to_string()
}

#[test]
fn every_command_on_a_record_runs_from_any_folder() {
    let boards = Boards::new();
    for caller in boards.callers() {
        let task = boards.task("a");
        let other = boards.task("a");
        assert_eq!(caller.json(&["record", "show", &task])["workspace_id"], "a");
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

#[test]
fn opening_under_a_parent_takes_the_parents_workspace() {
    let boards = Boards::new();
    let plan = ["spec", "open", "--body", "Plan", "--project", "api"];
    let spec = boards.open("a", &plan);
    let map = boards.open(
        "a",
        &[
            "wayfinder",
            "open",
            "--body",
            "Map",
            "--project",
            "api",
            "--project",
            "web",
        ],
    );
    for caller in boards.callers() {
        let scope = |args: &[&str]| {
            let opened = caller.json(args);
            assert_eq!(opened["workspace_id"], "a", "{args:?}");
            opened["project_scope"]["project_slugs"].clone()
        };
        assert_eq!(
            scope(&["task", "under-spec", "--spec", &spec, "--body", "Step"]),
            json!(["a/api"])
        );
        let task = [
            "task",
            "under-wayfinder",
            "--wayfinder",
            &map,
            "--body",
            "x",
        ];
        let ask = ["grilling", "open", "--wayfinder", &map, "--body", "x"];
        assert_eq!(scope(&ask), json!(["a/api", "a/web"]));
        // A bare Slug is in the parent's Workspace, whatever folder names it.
        for project in ["web", "a/web"] {
            for open in [&task, &ask] {
                let open = [&open[..], &["--project", project]].concat();
                assert_eq!(scope(&open), json!(["a/web"]));
            }
        }
        for open in [&task, &ask] {
            caller
                .run(&[&open[..], &["--project", "b/web"]].concat())
                .refused(1, "cross-workspace-record");
            caller
                .run(&[&open[..], &["--project", "nowhere"]].concat())
                .refused(1, "project-not-found");
        }
    }
    for open in [
        &["task", "under-spec", "--spec", "999", "--body", "x"][..],
        &[
            "task",
            "under-wayfinder",
            "--wayfinder",
            "999",
            "--body",
            "x",
        ],
        &[
            "grilling",
            "open",
            "--wayfinder",
            "999",
            "--body",
            "x",
            "--project",
            "web",
        ],
    ] {
        boards.in_b.run(open).refused(1, "record-not-found");
    }
}

#[test]
fn a_relationship_across_two_workspaces_is_refused_and_leaves_no_trace() {
    let boards = Boards::new();
    let (here, there) = (boards.task("a"), boards.task("b"));
    let spec = boards.open("a", &["spec", "open", "--body", "Plan", "--project", "api"]);
    let aim = ["initiative", "open", "--body", "Aim", "--no-projects"];
    let aim = boards.open("b", &aim);
    for (from, kind, to) in [
        (&here, "waits-for", &there),
        (&there, "generated-by", &here),
        (&spec, "initiative", &aim),
    ] {
        for caller in boards.callers() {
            caller
                .run(&["record", "relate", from, "--kind", kind, "--to", to])
                .refused(1, "cross-workspace-record");
        }
        let shown = boards.anywhere.json(&["record", "show", from]);
        assert_eq!(shown["relationships"], json!([]));
    }
}

#[test]
fn a_command_on_a_record_refuses_a_workspace() {
    let boards = Boards::new();
    let task = boards.task("a");
    let spec = boards.open("a", &["spec", "open", "--body", "Plan", "--project", "api"]);
    for command in [
        &["record", "show", &task][..],
        &["record", "start", &task],
        &["record", "finding", "list", &task],
        &["task", "under-spec", "--spec", &spec, "--body", "Step"],
        &["checkout", "set", &task],
        &["checkout", "clear", &task],
    ] {
        let message = boards
            .anywhere
            .run(&[command, &["--workspace", "a", "--json"]].concat())
            .refused_json(2, "usage");
        assert!(message.contains("--workspace"), "{message}");
    }
    let shown = boards.anywhere.json(&["record", "show", &task]);
    assert_eq!(shown["status"], "open");
    assert_eq!(
        boards.world.person().json(&["record", "updates", &task])["updates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
