//! One `record open --type X [--under ID [--kind K]]` opens a Record of any type the Scheme
//! declares, and pins it to the Scheme Version that decides it.
use crate::support::{Board, Ran};
use serde_json::{Value, json};

impl Board {
    /// Opens a Record with `record open --type` and these further flags; answers its id.
    fn open_type(&self, record_type: &str, flags: &[&str]) -> String {
        self.open(
            &[
                &["record", "open", "--type", record_type, "--body", "Work"],
                flags,
            ]
            .concat(),
        )
    }

    /// Opens a Record with `record open --type` and these flags, which must be refused with
    /// `word`; answers the message.
    #[track_caller]
    fn open_refused(&self, record_type: &str, flags: &[&str], word: &str) -> String {
        let args = [
            &["record", "open", "--type", record_type, "--body", "Work"],
            flags,
        ]
        .concat();
        Ran::from(self.human(&args)).refused(1, word)
    }
}

#[test]
fn record_open_opens_any_type_and_names_the_version_it_pins_to() {
    let board = Board::new();
    let output = board.human(&[
        "record",
        "open",
        "--type",
        "spec",
        "--project",
        "api",
        "--body",
        "Plan",
    ]);
    let said = Ran::from(output).ok();
    let id = said
        .strip_prefix("Opened spec ")
        .and_then(|rest| rest.strip_suffix(" (open, default@1)\n"))
        .unwrap_or_else(|| panic!("{said}"));
    let shown = board.show(id);
    assert_eq!(shown["record_type"], json!("spec"));
    assert_eq!(shown["project_scope"], json!(["api"]));
    for record_type in ["generic", "task", "wayfinder", "initiative"] {
        let opened = board.json(&[
            "record",
            "open",
            "--type",
            record_type,
            "--no-projects",
            "--body",
            "Work",
        ]);
        assert_eq!(opened["record_type"], json!(record_type));
        assert_eq!(opened["scheme"], json!({"name": "default", "version": 1}));
    }
    board.stop();
}

#[test]
fn without_under_a_scope_is_required_and_a_parent_required_type_is_refused() {
    let board = Board::new();
    let alone = ["record", "open", "--type", "task", "--body", "Work"];
    let message = Ran::from(board.forge(&alone)).refused_json(2, "usage");
    for said in [
        "--project",
        "--no-projects",
        "--under",
        "forge-workspaces here",
    ] {
        assert!(message.contains(said), "{message}");
    }
    let both = [&alone[..], &["--project", "api", "--no-projects"]].concat();
    Ran::from(board.forge(&both)).refused_json(2, "usage");
    let message = board.open_refused("grilling", &["--no-projects"], "parent-required");
    assert!(
        message.starts_with("a grilling on default@1 opens only with --under"),
        "{message}"
    );
    let message = board.open_refused("epic", &["--no-projects"], "unknown-record-type");
    assert!(
        message.starts_with(
            "default@1 has no type epic; its types are generic, grilling, initiative, spec, task, wayfinder"
        ),
        "{message}"
    );
    board.stop();
}

#[test]
fn a_child_takes_its_parents_whole_scope_or_part_of_it_then_its_project_count() {
    let board = Board::new();
    board.json(&["project", "add", "web"]);
    let spec = board.open_type("spec", &["--project", "api"]);
    let wayfinder = board.open_type("wayfinder", &["--project", "api", "--project", "web"]);

    let task = board.json(&[
        "record", "open", "--type", "task", "--under", &spec, "--body", "Work",
    ]);
    assert_eq!(task["project_scope"], json!(["api"]));
    assert_eq!(
        task["relationships"],
        // Changed: a link has the type and title of both its ends.
        json!([{
            "kind": "child-of",
            "behaviour": "tree",
            "from_id": task["id"],
            "from_type": "task",
            "from_title": "Work",
            "to_id": spec.parse::<u64>().unwrap(),
            "to_type": "spec",
            "to_title": "Work",
        }])
    );
    let grilling = board.open_type("grilling", &["--under", &wayfinder]);
    assert_eq!(
        board.show(&grilling)["project_scope"],
        json!(["api", "web"])
    );
    let narrowed = board.open_type("task", &["--under", &wayfinder, "--project", "web"]);
    assert_eq!(board.show(&narrowed)["project_scope"], json!(["web"]));

    // Inheriting both Projects is too many for a Task.
    let message = board.open_refused("task", &["--under", &wayfinder], "project-count");
    assert!(
        message.starts_with("a task on default@1 takes at most one Project"),
        "{message}"
    );
    board.json(&["project", "add", "cli"]);
    let message = board.open_refused(
        "grilling",
        &["--under", &wayfinder, "--project", "cli"],
        "scope-mismatch",
    );
    assert!(message.contains("cli"), "{message}");
    board.open_refused(
        "grilling",
        &["--under", &wayfinder, "--no-projects"],
        "scope-mismatch",
    );
    let projectless = board.open_type("wayfinder", &["--no-projects"]);
    board.open_refused(
        "task",
        &["--under", &projectless, "--project", "api"],
        "scope-mismatch",
    );
    let child = board.open_type("task", &["--under", &projectless]);
    assert_eq!(board.show(&child)["project_scope"], json!([]));
    board.stop();
}

#[test]
fn a_done_parent_never_gains_a_child() {
    let board = Board::new();
    // The intended tightening (spec, Further Notes): a Done Wayfinder or Generic no longer gains
    // a child either.
    for (parent_type, child_type, scope) in [
        ("spec", "task", ["--project", "api"]),
        ("wayfinder", "task", ["--project", "api"]),
        ("wayfinder", "grilling", ["--project", "api"]),
        ("generic", "generic", ["--project", "api"]),
        ("task", "generic", ["--project", "api"]),
    ] {
        let parent = board.open_type(parent_type, &scope);
        board.start(&parent);
        board.done(&parent);
        let message = board.open_refused(child_type, &["--under", &parent], "parent-done");
        assert!(
            message.starts_with(&format!(
                "Record {parent} is Done; a Done Record never gains a child"
            )),
            "{message}"
        );
    }
    board.stop();
}

#[test]
fn a_generic_opens_under_a_generic_or_a_task_and_a_pair_no_kind_allows_is_refused() {
    let board = Board::new();
    let generic = board.open_type("generic", &["--project", "api"]);
    let task = board.open_type("task", &["--project", "api"]);
    // The intended loosening: a Generic opens under a Generic or a Task.
    for parent in [&generic, &task] {
        let child = board.open_type("generic", &["--under", parent]);
        assert_eq!(board.show(&child)["project_scope"], json!(["api"]));
    }
    let spec = board.open_type("spec", &["--project", "api"]);
    let message = board.open_refused("generic", &["--under", &spec], "pair-not-allowed");
    assert!(
        message.starts_with("default@1 does not allow a generic under a spec"),
        "{message}"
    );
    let message = board.open_refused(
        "task",
        &["--under", &spec, "--kind", "waits-for"],
        "pair-not-allowed",
    );
    assert!(message.contains("tree Kind"), "{message}");
    let message = board.open_refused(
        "task",
        &["--under", &spec, "--kind", "blocks"],
        "unknown-kind",
    );
    assert!(
        message.starts_with("default@1 has no Kind blocks; its Kinds are child-of"),
        "{message}"
    );
    board.open_type("task", &["--under", &spec, "--kind", "child-of"]);
    board.stop();
}

// Changed: the fixtures are Scheme files that `scheme register` registers, no longer rows written
// behind the daemon's back.
/// `default@2`: two `tree` Kinds allow a Task under an Epic.
const TWO_TREE_KINDS: &str = r#"
scheme = "default"

[types.epic]
ready = "planning"

[types.task]

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "task", to = "epic" }]

[kinds.step-of]
behaviour = "tree"
pairs = [{ from = "*", to = "epic" }]
"#;

/// `default@2`: no `wayfinder`, so a child of an older Wayfinder pins to the Wayfinder's version.
const NO_WAYFINDER: &str = r#"
scheme = "default"

[types.task]
"#;

#[test]
fn kind_is_needed_only_when_two_tree_kinds_allow_the_pair() {
    let board = Board::new();
    board.register(TWO_TREE_KINDS);
    let epic = board.open_type("epic", &["--no-projects"]);
    let message = board.open_refused("task", &["--under", &epic], "ambiguous-kind");
    assert!(
        message.starts_with(
            "default@2 allows task under epic through child-of and step-of; choose one with --kind"
        ),
        "{message}"
    );
    let task = board.json(&[
        "record", "open", "--type", "task", "--under", &epic, "--kind", "child-of", "--body",
        "Work",
    ]);
    assert_eq!(task["scheme"], json!({"name": "default", "version": 2}));
    assert_eq!(task["relationships"][0]["kind"], json!("child-of"));
    let message = board.open_refused(
        "epic",
        &["--under", &epic, "--kind", "child-of"],
        "pair-not-allowed",
    );
    assert!(
        message.starts_with("default@2 does not allow epic child-of epic"),
        "{message}"
    );
    board.stop();
}

#[test]
fn a_child_pins_to_its_parents_version_when_the_current_one_cannot_open_it() {
    let board = Board::new();
    let wayfinder = board.open_type("wayfinder", &["--no-projects"]);
    board.register(NO_WAYFINDER);
    let child = board.json(&[
        "record", "open", "--type", "task", "--under", &wayfinder, "--body", "Work",
    ]);
    assert_eq!(child["scheme"], json!({"name": "default", "version": 1}));
    let output = board.human(&[
        "record",
        "open",
        "--type",
        "task",
        "--no-projects",
        "--body",
        "New",
    ]);
    let said = Ran::from(output).ok();
    assert!(said.ends_with(" (open, default@2)\n"), "{said}");
    board.stop();
}

/// `default@2`: `wayfinder` renamed to `map`, with the same tree pairs.
const WAYFINDER_RENAMED: &str = r#"
scheme = "default"

[types.task]
[types.map]
ready = "planning"
[types.grilling]
ready = "hitl"
parent-required = true

[kinds.child-of]
behaviour = "tree"
pairs = [
  { from = "task", to = "map" },
  { from = "grilling", to = "map" },
]
"#;

#[test]
fn a_child_pins_to_its_parents_version_after_a_registration_renames_the_parents_type() {
    let board = Board::new();
    let wayfinder = board.open_type("wayfinder", &["--no-projects"]);
    board.register(WAYFINDER_RENAMED);
    for child in ["task", "grilling"] {
        let opened = board.json(&[
            "record", "open", "--type", child, "--under", &wayfinder, "--body", "Work",
        ]);
        assert_eq!(
            opened["scheme"],
            json!({"name": "default", "version": 1}),
            "{child}"
        );
        assert_eq!(opened["relationships"][0]["kind"], json!("child-of"));
    }
    let map = board.open_type("map", &["--no-projects"]);
    let child = board.json(&[
        "record", "open", "--type", "task", "--under", &map, "--body", "Work",
    ]);
    assert_eq!(child["scheme"], json!({"name": "default", "version": 2}));
    let message = board.open_refused("wayfinder", &["--no-projects"], "unknown-record-type");
    assert!(
        message.starts_with("default@2 has no type wayfinder; its types are grilling, map, task"),
        "{message}"
    );
    board.stop();
}

#[test]
fn the_typed_open_commands_and_generated_by_are_gone() {
    let board = Board::new();
    for removed in [
        &["spec", "open", "--project", "api", "--body", "Plan"][..],
        &["task", "open", "--project", "api", "--body", "Work"],
        &["task", "under-spec", "--spec", "1", "--body", "Work"],
        &[
            "task",
            "under-wayfinder",
            "--wayfinder",
            "1",
            "--body",
            "Work",
        ],
        &["wayfinder", "open", "--no-projects", "--body", "Map"],
        &["grilling", "open", "--wayfinder", "1", "--body", "Ask"],
        &["initiative", "open", "--no-projects", "--body", "Aim"],
        &[
            "record",
            "open",
            "--type",
            "task",
            "--no-projects",
            "--generated-by",
            "1",
            "--body",
            "W",
        ],
    ] {
        Ran::from(board.forge(removed)).refused_json(2, "usage");
    }
    for method in [
        "record_openSpec",
        "record_openTask",
        "record_openWayfinder",
        "record_openInitiative",
        "record_openTaskUnderSpec",
        "record_openTaskUnderWayfinder",
        "record_openGrillingUnderWayfinder",
    ] {
        let error = board.rpc(method, json!({"body": "Work", "generated_by_ids": []}));
        assert!(error.to_string().contains("not found"), "{method}: {error}");
    }
    board.stop();
}

#[test]
fn record_open_over_rpc_takes_a_parent_and_inherits_its_scope() {
    let board = Board::new();
    let spec = board.open_type("spec", &["--project", "api"]);
    let opened: Value = super::support::runtime().block_on(async {
        use jsonrpsee::core::client::ClientT;
        board
            .world
            .client()
            .request(
                "record_open",
                jsonrpsee::rpc_params![json!({"record_type": "task", "parent_id": spec.parse::<u64>().unwrap(), "body": "Work"})],
            )
            .await
            .unwrap()
    });
    assert_eq!(opened["project_scope"], json!(["api"]));
    let refused = board.rpc(
        "record_open",
        json!({"record_type": "task", "body": "Work"}),
    );
    assert!(
        refused.to_string().contains("missing-project-scope"),
        "{refused}"
    );
    board.stop();
}
