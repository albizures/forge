//! Record commands and the typed contract are confined to the explicitly or cwd-selected
//! Workspace.
use crate::support::{World, repository, runtime};
use forge_records_rpc::{RecordApiClient, RecordIdRequest, RecordSelection, SelectedRecordRequest};
use std::{path::Path, process::Output};

fn json(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_str(&String::from_utf8(output.stdout).unwrap()).unwrap()
}
fn rejected(output: Output) {
    assert!(
        !output.status.success(),
        "unexpected success: {}",
        String::from_utf8(output.stdout).unwrap()
    );
}

#[test]
fn waits_for_round_trips_cli_rpc_and_human_inspection() {
    let world = World::new();
    let fixture = world.root().join("one");
    std::fs::create_dir_all(&fixture).unwrap();
    let run = |args: &[&str]| {
        world
            .person()
            .in_directory(&fixture)
            .command(args)
            .output()
            .unwrap()
    };
    json(run(&[
        "workspace",
        "add",
        "one",
        "--root",
        fixture.to_str().unwrap(),
        "--json",
    ]));
    let open = || {
        json(run(&["task", "open", "--body", "work", "--json"]))["id"]
            .as_u64()
            .unwrap()
            .to_string()
    };
    let from = open();
    let to = open();
    let record = json(run(&[
        "record",
        "relate",
        &from,
        "--kind",
        "waits-for",
        "--to",
        &to,
        "--json",
    ]));
    assert_eq!(record["relationships"][0]["kind"], "waits-for");
    assert!(record["relationships"][0].get("ordering_only").is_none());
    let inspected = json(run(&["record", "show", &from, "--json"]));
    assert_eq!(inspected["relationships"], record["relationships"]);
    let ready = json(run(&["ready", "--blocked", "--json"]));
    assert!(ready["records"].as_array().unwrap().iter().any(|entry| {
        entry["record"]["id"] == from.parse::<u64>().unwrap()
            && entry["blocked_by"] == serde_json::json!([to.parse::<u64>().unwrap()])
    }));
    let duplicate = run(&[
        "record",
        "relate",
        &from,
        "--kind",
        "waits-for",
        "--to",
        &to,
    ]);
    assert!(!duplicate.status.success());
    let human = run(&["record", "show", &from]);
    assert!(human.status.success());
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains(&format!("Relationship waits-for {from} -> {to}"))
    );
    let history = run(&["record", "updates", &from]);
    assert!(history.status.success());
    assert!(
        String::from_utf8(history.stdout)
            .unwrap()
            .contains("relationship-added")
    );
    let removed = json(run(&[
        "record",
        "unrelate",
        &from,
        "--kind",
        "waits-for",
        "--to",
        &to,
        "--json",
    ]));
    assert_eq!(removed["relationships"], serde_json::json!([]));
}

#[test]
#[allow(clippy::too_many_lines)]
fn record_commands_and_rpc_are_confined_by_explicit_or_client_cwd_selection() {
    let mut world = World::new();
    let fixture = world.root();
    let run = |args: &[&str], cwd: &Path| {
        world
            .person()
            .in_directory(cwd)
            .command(args)
            .output()
            .unwrap()
    };
    for workspace in ["one", "two"] {
        let root = fixture.join(workspace);
        std::fs::create_dir_all(&root).unwrap();
        json(run(
            &[
                "workspace",
                "add",
                workspace,
                "--root",
                root.to_str().unwrap(),
                "--json",
            ],
            &fixture,
        ));
        for slug in ["api", "web"] {
            let root = root.join(slug);
            repository(&root);
            json(run(
                &[
                    "add",
                    "project",
                    root.to_str().unwrap(),
                    slug,
                    "--workspace",
                    workspace,
                    "--json",
                ],
                &fixture,
            ));
        }
    }
    let outside = &fixture;
    let one = fixture.join("one");
    let two = fixture.join("two");
    let map = json(run(
        &[
            "wayfinder",
            "open",
            "--body",
            "local map",
            "--workspace",
            "one",
            "--json",
        ],
        outside,
    ));
    assert_eq!(map["workspace_id"], "one");
    assert_eq!(map["project_scope"]["project_slugs"], serde_json::json!([]));
    let map_id = map["id"].to_string();
    let initiative = json(run(
        &["initiative", "open", "--body", "local initiative", "--json"],
        &one,
    ));
    let initiative_id = initiative["id"].to_string();
    json(run(
        &[
            "record",
            "relate",
            &map_id,
            "--kind",
            "initiative",
            "--to",
            &initiative_id,
            "--json",
        ],
        &one,
    ));
    let foreign_initiative = json(run(
        &[
            "initiative",
            "open",
            "--body",
            "foreign initiative",
            "--json",
        ],
        &two,
    ));
    rejected(run(
        &[
            "record",
            "relate",
            &map_id,
            "--kind",
            "initiative",
            "--to",
            &foreign_initiative["id"].to_string(),
            "--workspace",
            "one",
        ],
        outside,
    ));
    let map = json(run(&["record", "show", &map_id, "--json"], &one));
    assert_eq!(map["relationships"].as_array().unwrap().len(), 1);
    let task = json(run(
        &[
            "task",
            "under-wayfinder",
            "--wayfinder",
            &map_id,
            "--body",
            "local task",
            "--workspace",
            "one",
            "--json",
        ],
        outside,
    ));
    let task_id = task["id"].to_string();
    let grilling = json(run(
        &[
            "grilling",
            "open",
            "--wayfinder",
            &map_id,
            "--body",
            "local decision",
            "--json",
        ],
        &one,
    ));
    let grilling_id = grilling["id"].to_string();
    json(run(
        &[
            "record",
            "relate",
            &task_id,
            "--kind",
            "waits-for",
            "--to",
            &grilling_id,
            "--json",
        ],
        &one,
    ));
    let foreign_task = json(run(
        &["task", "open", "--body", "foreign task", "--json"],
        &two,
    ));
    let foreign_task_id = foreign_task["id"].to_string();
    for kind in ["waits-for", "generated-by"] {
        rejected(run(
            &[
                "record",
                "relate",
                &task_id,
                "--kind",
                kind,
                "--to",
                &foreign_task_id,
                "--workspace",
                "one",
            ],
            outside,
        ));
    }
    rejected(run(
        &[
            "task",
            "under-wayfinder",
            "--wayfinder",
            &map_id,
            "--body",
            "wrong parent",
            "--workspace",
            "two",
        ],
        outside,
    ));
    rejected(run(
        &[
            "grilling",
            "open",
            "--wayfinder",
            &map_id,
            "--body",
            "wrong parent",
            "--workspace",
            "two",
        ],
        outside,
    ));
    let projected = json(run(
        &[
            "wayfinder",
            "open",
            "--body",
            "multi project",
            "--project",
            "one/api",
            "--project",
            "one/web",
            "--json",
        ],
        outside,
    ));
    assert_eq!(
        projected["project_scope"]["project_slugs"],
        serde_json::json!(["one/api", "one/web"])
    );
    rejected(run(
        &[
            "wayfinder",
            "open",
            "--body",
            "mixed",
            "--project",
            "one/api",
            "--project",
            "two/api",
        ],
        outside,
    ));
    rejected(run(
        &[
            "spec",
            "open",
            "--body",
            "conflict",
            "--workspace",
            "two",
            "--project",
            "one/api",
        ],
        outside,
    ));
    let spec = json(run(
        &[
            "spec",
            "open",
            "--body",
            "qualified selection",
            "--project",
            "one/api",
            "--json",
        ],
        outside,
    ));
    assert_eq!(spec["workspace_id"], "one");
    rejected(run(
        &[
            "task",
            "under-spec",
            "--spec",
            &spec["id"].to_string(),
            "--body",
            "wrong",
            "--workspace",
            "two",
        ],
        outside,
    ));
    let list_before = json(run(
        &["record", "list", "--workspace", "one", "--json"],
        outside,
    ));
    rejected(run(
        &[
            "record",
            "open",
            "--body",
            "wrong generator",
            "--no-projects",
            "--workspace",
            "one",
            "--generated-by",
            &foreign_task_id,
        ],
        outside,
    ));
    assert_eq!(
        json(run(
            &["record", "list", "--workspace", "one", "--json"],
            outside
        )),
        list_before
    );
    for args in [
        vec!["record", "show", &task_id],
        vec!["record", "edit", &task_id, "--body", "bad"],
        vec!["record", "start", &task_id],
        vec!["record", "done", &task_id],
        vec!["record", "comment", &task_id, "--message", "bad"],
        vec!["record", "comments", &task_id],
        vec!["record", "updates", &task_id],
    ] {
        rejected(run(&args, &two));
    }
    rejected(run(&["record", "show", &task_id], outside));
    rejected(run(&["record", "list"], outside));
    rejected(run(&["ready"], outside));
    rejected(run(&["task", "open", "--body", "unselected"], outside));
    let selected = json(run(
        &["record", "show", &task_id, "--workspace", "one", "--json"],
        &two,
    ));
    assert_eq!(selected["workspace_id"], "one");
    let ready = json(run(
        &[
            "ready",
            "--workspace",
            "one",
            "--planning",
            "--include-hitl",
            "--blocked",
            "--json",
        ],
        outside,
    ));
    assert!(
        ready["records"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["record"]["workspace_id"] == "one")
    );
    assert!(
        ready["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["record"]["id"] == task["id"]
                && entry["blocked_by"] == serde_json::json!([grilling["id"]]))
    );
    let two_list = json(run(&["record", "list", "--json"], &two));
    assert_eq!(two_list["records"].as_array().unwrap().len(), 2);
    json(run(
        &["record", "comment", &task_id, "--message", "kept", "--json"],
        &one,
    ));
    let comments = json(run(&["record", "comments", &task_id, "--json"], &one));
    let comment_id = comments["comments"][0]["id"].to_string();
    rejected(run(
        &["record", "comment", "delete", &task_id, &comment_id],
        &two,
    ));
    json(run(
        &[
            "record",
            "unrelate",
            &task_id,
            "--kind",
            "waits-for",
            "--to",
            &grilling_id,
            "--json",
        ],
        &one,
    ));
    json(run(&["record", "start", &task_id, "--json"], &one));
    // Notes stay inside the Record's Workspace.
    let check = json(run(
        &[
            "record",
            "check",
            "add",
            &task_id,
            "--name",
            "Review",
            "--verdict",
            "pass",
            "--message",
            "Read it",
            "--json",
        ],
        &one,
    ))["id"]
        .to_string();
    rejected(run(&["record", "check", "list", &task_id, "--json"], &two));
    rejected(run(&["record", "check", "delete", &check, "--json"], &two));
    rejected(run(
        &[
            "record",
            "check",
            "add",
            &task_id,
            "--name",
            "Review",
            "--verdict",
            "fail",
            "--message",
            "Forbidden",
            "--json",
        ],
        &two,
    ));
    rejected(run(
        &[
            "record",
            "finding",
            "raise",
            &task_id,
            "--message",
            "Forbidden",
            "--json",
        ],
        &two,
    ));
    rejected(run(
        &["record", "finding", "list", &task_id, "--json"],
        &two,
    ));
    json(run(
        &[
            "record",
            "done",
            &task_id,
            "--message",
            "verified",
            "--json",
        ],
        &one,
    ));

    // The typed RPC contract also rejects missing/relative client context and explicit conflicts.
    let client = world.client();
    let runtime = runtime();
    for selection in [
        RecordSelection::default(),
        RecordSelection {
            workspace: None,
            cwd: Some("relative".into()),
        },
        RecordSelection {
            workspace: Some("two".into()),
            cwd: None,
        },
    ] {
        assert!(
            runtime
                .block_on(client.show(SelectedRecordRequest {
                    selection,
                    record: RecordIdRequest {
                        id: task["id"].as_u64().unwrap()
                    }
                }))
                .is_err()
        );
    }
    let before = json(run(
        &["record", "list", "--workspace", "one", "--json"],
        outside,
    ));
    assert!(
        runtime
            .block_on(client.open_spec(SelectedRecordRequest::selected(
                "one",
                forge_records_rpc::OpenSpecRequest {
                    body: "API conflict".into(),
                    project_slug: "two/api".into(),
                    generated_by_ids: vec![],
                }
            )))
            .is_err()
    );
    for projects in [
        vec!["one/api".into(), "two/api".into()],
        vec!["two/api".into()],
    ] {
        assert!(
            runtime
                .block_on(client.open_initiative(SelectedRecordRequest::selected(
                    "one",
                    forge_records_rpc::OpenRecordRequest {
                        body: "API mixed ownership".into(),
                        project_scope: forge_records_rpc::ProjectScopeRequest {
                            project_slugs: projects
                        },
                        generated_by_ids: vec![],
                    }
                )))
                .is_err()
        );
    }
    assert_eq!(
        json(run(
            &["record", "list", "--workspace", "one", "--json"],
            outside
        )),
        before
    );
    let selected = runtime
        .block_on(client.show(SelectedRecordRequest::selected(
            "one",
            RecordIdRequest {
                id: task["id"].as_u64().unwrap(),
            },
        )))
        .unwrap();
    assert_eq!(selected.workspace_id, "one");
    world.stop();
    world.start();
    let shown = json(
        world
            .person()
            .command(&[
                "record",
                "show",
                &task["id"].to_string(),
                "--workspace",
                "one",
                "--json",
            ])
            .output()
            .unwrap(),
    );
    assert_eq!(shown["workspace_id"], "one");
}
