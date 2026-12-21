//! Registering and inspecting Scheme Versions (ADR-0018): a Board owner prints `default@1`, edits
//! it, registers it as `default@2` and opens Records of the new types.
use crate::support::{Board, Ran};
use serde_json::json;

/// A Scheme file with a `bug` type of its own settings beside a `task`.
const BUGS: &str = r#"
scheme = "default"

[types.task]
capabilities = ["checks"]

[types.bug]
capabilities = ["findings", "checkout"]
projects = "one"
ready = "hitl"
"#;

#[test]
fn a_registered_file_becomes_the_next_version_and_opens_its_own_types() {
    let board = Board::new();
    let file = board.scheme_file("bugs.toml", BUGS);
    let said = Ran::from(board.human(&["scheme", "register", &file])).ok();
    assert_eq!(said, "Registered default@2\n");

    let refused = board
        .caller()
        .run(&[
            "record",
            "open",
            "--type",
            "bug",
            "--no-projects",
            "--body",
            "B",
        ])
        .refused(1, "project-count");
    assert!(
        refused.starts_with("a bug on default@2 takes exactly one Project"),
        "{refused}"
    );
    let bug = board.json(&[
        "record",
        "open",
        "--type",
        "bug",
        "--project",
        "api",
        "--body",
        "Crash",
    ]);
    assert_eq!(bug["scheme"], json!({"name": "default", "version": 2}));
    assert_eq!(bug["capabilities"], json!(["findings", "checkout"]));
    let ready = board.json(&["ready", "--include-hitl"]);
    assert_eq!(ready["records"][0]["record"]["id"], bug["id"]);
    board.stop();
}

#[test]
fn a_refused_file_registers_nothing_and_lists_every_problem() {
    let board = Board::new();
    let file = board.scheme_file(
        "bad.toml",
        r#"
scheme = "default"
version = 2

[types.bug]
colour = "red"

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "epic" }]
"#,
    );
    let said = board
        .caller()
        .run(&["scheme", "register", &file])
        .refused(1, "scheme-refused");
    assert_eq!(
        said,
        "nothing was registered, because of 3 problems\n\
         unknown-key version is not a key of a Scheme file\n\
         unknown-key types.bug.colour is not a key of a Scheme file\n\
         undeclared-type kinds.child-of.pairs[0].to \"epic\" is not a Record Type of this Scheme\n"
    );

    let output = board.forge(&["scheme", "check", &file]);
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(printed["error"]["word"], "scheme-refused");
    assert_eq!(
        printed["error"]["problems"][2],
        json!({"word": "undeclared-type", "location": "kinds.child-of.pairs[0].to", "message": "\"epic\" is not a Record Type of this Scheme"})
    );
    let listed = board.json(&["scheme", "list"]);
    assert_eq!(listed["versions"].as_array().unwrap().len(), 1);
    board.stop();
}

/// `2026-12-22T14:30Z`, the registration time as `scheme list` and `scheme show` print it.
fn is_minute(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.len() == 17
        && text.ends_with('Z')
        && bytes[10] == b'T'
        && text[..10].split('-').count() == 3
        && text[11..16].contains(':')
}

#[test]
fn check_registers_nothing_and_list_shows_every_version_with_its_open_records() {
    let board = Board::new();
    board.task("On default@1");
    let done = board.task("Done on default@1");
    board.start(&done);
    board.done(&done);
    let file = board.scheme_file("bugs.toml", BUGS);
    let said = Ran::from(board.human(&["scheme", "check", &file])).ok();
    assert_eq!(said, "Would register default@2\n");
    assert_eq!(
        board.json(&["scheme", "check", &file]),
        json!({"name": "default", "version": 2})
    );
    let said = Ran::from(board.human(&["scheme", "list"])).ok();
    let fields: Vec<&str> = said.trim_end().split("  ").collect();
    assert_eq!(fields.len(), 4, "{said}");
    assert_eq!(
        (fields[0], fields[2], fields[3]),
        ("default@1", "built-in, current", "1 open Record")
    );
    assert!(is_minute(fields[1]), "{said}");

    assert_eq!(board.register(BUGS), 2);
    board.task("On default@2");
    board.task("Also on default@2");
    let said = Ran::from(board.human(&["scheme", "list"])).ok();
    let lines: Vec<Vec<&str>> = said
        .lines()
        .map(|line| line.split("  ").collect())
        .collect();
    assert_eq!(
        lines.iter().map(|f| (f[0], f[2], f[3])).collect::<Vec<_>>(),
        [
            ("default@1", "built-in", "1 open Record"),
            ("default@2", "current", "2 open Records")
        ]
    );
    let listed = board.json(&["scheme", "list"]);
    let second = &listed["versions"][1];
    assert_eq!(
        (
            &second["name"],
            &second["version"],
            &second["built_in"],
            &second["current"],
            &second["open_records"]
        ),
        (
            &json!("default"),
            &json!(2),
            &json!(false),
            &json!(true),
            &json!(2)
        )
    );
    assert!(
        second["registered_at"].as_str().unwrap().ends_with('Z'),
        "{second}"
    );

    let said = board
        .caller()
        .run(&["scheme", "register", &file])
        .refused(1, "scheme-unchanged");
    assert_eq!(said, "matches default@2\n");
    board
        .caller()
        .run(&["scheme", "check", &file])
        .refused(1, "scheme-unchanged");
    board.stop();
}

#[test]
fn show_prints_a_version_as_a_scheme_file_that_registers_again() {
    let board = Board::new();
    let shown = Ran::from(board.human(&["scheme", "show", "default@1"])).ok();
    let (header, file) = shown.split_once('\n').unwrap();
    let registered = header
        .strip_prefix("# default@1, registered ")
        .and_then(|rest| rest.strip_suffix(", built-in, current"))
        .unwrap_or_else(|| panic!("{header}"));
    assert!(is_minute(registered), "{header}");
    // Every default is written out.
    assert!(
        file.contains("\n[types.generic]\ncapabilities = [\"checks\", \"findings\"]\nprojects = \"any\"\nready = \"never\"\ndraft = false\nparent-required = false\n"),
        "{file}"
    );
    assert_eq!(Ran::from(board.human(&["scheme", "show"])).ok(), shown);
    let refused = board
        .caller()
        .run(&["scheme", "show", "default@1", "--source"])
        .refused(1, "no-source");
    assert!(refused.starts_with("default@1 is built in"), "{refused}");
    let json = board.json(&["scheme", "show", "default@1"]);
    assert_eq!(
        json["definition"]["types"]["task"]["projects"],
        "at-most-one"
    );
    assert_eq!(json["source"], json!(null));

    // The printed file is the starting point: edited, it registers as the next version.
    let edited = format!("{shown}\n[types.bug]\n");
    assert_eq!(board.register(&edited), 2);
    let source = Ran::from(board.human(&["scheme", "show", "default@2", "--source"])).ok();
    assert_eq!(source, edited);
    let shown = Ran::from(board.human(&["scheme", "show"])).ok();
    assert!(shown.starts_with("# default@2, registered "), "{shown}");
    assert!(
        shown.lines().next().unwrap().ends_with(", current"),
        "{shown}"
    );
    assert!(shown.contains("\n[types.bug]\n"), "{shown}");
    let old = Ran::from(board.human(&["scheme", "show", "default@1"])).ok();
    assert!(old.lines().next().unwrap().ends_with(", built-in"), "{old}");

    let refused = board
        .caller()
        .run(&["scheme", "show", "default@3"])
        .refused(1, "unknown-scheme-version");
    assert_eq!(
        refused,
        "this Board has no Scheme Version default@3; its versions are default@1, default@2\n"
    );
    board.stop();
}

#[test]
fn show_source_prints_the_registered_text_word_for_word() {
    let board = Board::new();
    let text = "# Our board\nscheme = \"default\"   # always default\n[types.note]";
    board.register(text);
    let source = Ran::from(board.human(&["scheme", "show", "--source"])).ok();
    assert_eq!(source, text);
    board.stop();
}

/// A Scheme file with only a `task`, and `waits-for` as a `group` Kind.
const WAITS_FOR_AS_GROUP: &str = r#"
scheme = "default"

[types.task]

[kinds.waits-for]
behaviour = "group"
pairs = [{ from = "task", to = "task" }]
"#;

/// The same file without `waits-for`.
const ONLY_TASKS: &str = r#"
scheme = "default"

[types.task]
"#;

#[test]
fn a_kind_keeps_its_behaviour_across_every_version() {
    let board = Board::new();
    let file = board.scheme_file("group.toml", WAITS_FOR_AS_GROUP);
    let refused = board
        .caller()
        .run(&["scheme", "register", &file])
        .refused(1, "scheme-refused");
    assert_eq!(
        refused,
        "nothing was registered, because of 1 problem\n\
         kind-behaviour-changed kinds.waits-for.behaviour waits-for is prerequisite in default@1, and a Kind keeps its Behaviour\n"
    );
    // Dropping the Kind for a version does not free its name.
    assert_eq!(board.register(ONLY_TASKS), 2);
    board
        .caller()
        .run(&["scheme", "check", &file])
        .refused(1, "scheme-refused");
    let listed = board.json(&["scheme", "list"]);
    assert_eq!(listed["versions"].as_array().unwrap().len(), 2);
    board.stop();
}

#[test]
fn an_older_versions_file_registers_again_as_a_new_number() {
    let board = Board::new();
    let shown = Ran::from(board.human(&["scheme", "show", "default@1"])).ok();
    assert_eq!(board.register(BUGS), 2);
    assert_eq!(
        board
            .caller()
            .run(&[
                "record",
                "open",
                "--type",
                "wayfinder",
                "--no-projects",
                "--body",
                "W"
            ])
            .refused(1, "unknown-record-type"),
        "default@2 has no type wayfinder; its types are bug, task\n"
    );

    assert_eq!(board.register(&shown), 3);
    let reopened = board.json(&[
        "record",
        "open",
        "--type",
        "wayfinder",
        "--no-projects",
        "--body",
        "W",
    ]);
    assert_eq!(reopened["scheme"], json!({"name": "default", "version": 3}));
    board.stop();
}

#[test]
fn list_by_type_matches_a_type_only_an_older_version_declares() {
    let board = Board::new();
    let spec = board.spec("Plan");
    board.register(ONLY_TASKS);
    let task = board.task("Work");

    let listed = board.json(&["record", "list", "--type", "spec"]);
    let ids: Vec<&serde_json::Value> = listed["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| &record["id"])
        .collect();
    assert_eq!(ids, [&json!(spec.parse::<u64>().unwrap())]);
    let listed = board.json(&["record", "list", "--type", "task"]);
    assert_eq!(
        listed["records"][0]["id"],
        json!(task.parse::<u64>().unwrap())
    );
    board
        .caller()
        .run(&["record", "list", "--type", "epic"])
        .refused(1, "unknown-record-type");
    board.stop();
}

#[test]
fn over_rpc_a_refusal_carries_its_problems_as_data() {
    let board = Board::new();
    let error = board.rpc(
        "scheme_register",
        json!({"text": "scheme = \"mine\"\n[types.task]\n"}),
    );
    let jsonrpsee::core::client::Error::Call(refusal) = error else {
        panic!("{error}");
    };
    let data: serde_json::Value = serde_json::from_str(refusal.data().unwrap().get()).unwrap();
    assert_eq!(data["word"], "scheme-refused");
    assert_eq!(data["problems"][0]["word"], "wrong-scheme-name");
    assert_eq!(data["problems"][0]["location"], "scheme");
    // Other refusals keep their word alone as data.
    let error = board.rpc("scheme_show", json!({"name": "default", "version": 9}));
    let jsonrpsee::core::client::Error::Call(refusal) = error else {
        panic!("{error}");
    };
    assert_eq!(refusal.data().unwrap().get(), "\"unknown-scheme-version\"");
    board.stop();
}

#[test]
fn a_file_that_cannot_be_read_is_refused_before_the_daemon_sees_it() {
    let board = Board::new();
    let refused = board
        .caller()
        .run(&["scheme", "register", "missing.toml"])
        .refused(1, "unreadable-scheme-file");
    assert!(refused.contains("missing.toml cannot be read"), "{refused}");
    board.caller().run(&["scheme", "show", "default"]).failed(2);
    board.stop();
}
