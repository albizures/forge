//! Opening Records by scope and listing them, by command and by the typed contract, are confined
//! to the Workspace chosen by `--workspace`, a Project Reference or a Workspace Marker.
use crate::support::{Caller, World, arg, runtime};
use forge_records_rpc::{RecordApiClient, WorkspaceRequest};
use std::process::Output;

fn json(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_str(&String::from_utf8(output.stdout).unwrap()).unwrap()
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
    json(run(&["workspace", "add", "one", "--json"]));
    json(run(&["workspace", "link", "one", "--json"]));
    let open = || {
        json(run(&[
            "task",
            "open",
            "--body",
            "work",
            "--no-projects",
            "--json",
        ]))["id"]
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
#[allow(clippy::too_many_lines)] // One story through the real CLI and the typed contract.
fn opening_by_scope_and_listing_are_confined_by_explicit_or_marker_selection() {
    let world = World::new();
    let outside = world.person().in_directory(world.root());
    let linked = |workspace: &str| {
        let folder = world.root().join(workspace);
        std::fs::create_dir_all(&folder).unwrap();
        outside.json(&["workspace", "add", workspace]);
        outside.json(&["workspace", "link", workspace, arg(&folder)]);
        for slug in ["api", "web"] {
            outside.json(&["project", "add", slug, "--workspace", workspace]);
        }
        world.person().in_directory(folder)
    };
    let one = linked("one");
    let two = linked("two");
    let map = outside.json(&[
        "wayfinder",
        "open",
        "--body",
        "local map",
        "--no-projects",
        "--workspace",
        "one",
    ]);
    assert_eq!(map["workspace_id"], "one");
    let aim = one.json(&["initiative", "open", "--body", "local aim", "--no-projects"]);
    assert_eq!(aim["workspace_id"], "one");
    let foreign = two.json(&["task", "open", "--body", "foreign task", "--no-projects"]);
    assert_eq!(foreign["workspace_id"], "two");
    let foreign_id = foreign["id"].to_string();

    let projected = outside.json(&[
        "wayfinder",
        "open",
        "--body",
        "multi project",
        "--project",
        "one/api",
        "--project",
        "one/web",
    ]);
    assert_eq!(
        projected["project_scope"]["project_slugs"],
        serde_json::json!(["one/api", "one/web"])
    );
    let spec = outside.json(&[
        "spec",
        "open",
        "--body",
        "qualified selection",
        "--project",
        "one/api",
    ]);
    assert_eq!(spec["workspace_id"], "one");

    let listed =
        |caller: &Caller, args: &[&str]| caller.json(&[&["record", "list"], args].concat());
    let before = listed(&outside, &["--workspace", "one"]);
    assert_eq!(before["records"].as_array().unwrap().len(), 4);
    assert_eq!(listed(&one, &[]), before);
    assert_eq!(listed(&two, &["--workspace", "one"]), before);
    assert_eq!(listed(&two, &[])["records"].as_array().unwrap().len(), 1);
    outside
        .run(&[
            "wayfinder",
            "open",
            "--body",
            "mixed",
            "--project",
            "one/api",
            "--project",
            "two/api",
        ])
        .refused(1, "cross-workspace-record");
    outside
        .run(&[
            "spec",
            "open",
            "--body",
            "conflict",
            "--workspace",
            "two",
            "--project",
            "one/api",
        ])
        .refused(1, "workspace-conflict");
    outside
        .run(&[
            "record",
            "open",
            "--body",
            "wrong generator",
            "--no-projects",
            "--workspace",
            "one",
            "--generated-by",
            &foreign_id,
        ])
        .refused(1, "cross-workspace-record");
    for unselected in [
        &["record", "list"][..],
        &["ready"],
        &["task", "open", "--body", "unselected", "--no-projects"],
    ] {
        outside
            .run(unselected)
            .refused(1, "workspace-selection-required");
    }

    let ready = outside.json(&["ready", "--workspace", "one", "--planning", "--blocked"]);
    let ready = ready["records"].as_array().unwrap();
    assert_eq!(ready.len(), 4);
    assert!(
        ready
            .iter()
            .all(|entry| entry["record"]["workspace_id"] == "one")
    );

    // The typed contract confines such a request to the Workspace it names, which must exist.
    let client = world.client();
    let runtime = runtime();
    assert!(
        runtime
            .block_on(client.ready(WorkspaceRequest::new(
                "nowhere",
                forge_records_rpc::ReadyRecordsRequest::default()
            )))
            .is_err()
    );
    assert!(
        runtime
            .block_on(client.open_spec(WorkspaceRequest::new(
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
                .block_on(client.open_initiative(WorkspaceRequest::new(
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
    assert_eq!(listed(&one, &[]), before);
}
