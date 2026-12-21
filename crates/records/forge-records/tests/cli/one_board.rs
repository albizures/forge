//! One board per Profile: Records of every Project are listed, related and opened together from
//! any folder, and leftover `.forge-records` files mean nothing.
use crate::support::{Caller, World};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs};

/// Projects `api` and `web`, and callers in an ordinary folder, in one with a leftover marker
/// and in one with a file of that name that never was a marker.
struct Places {
    _world: World,
    callers: [Caller; 3],
}

impl Places {
    fn new() -> Self {
        let world = World::new();
        let callers = [
            ("plain", None),
            ("linked", Some("workspace = \"factory\"\n")),
            ("broken", Some("nonsense")),
        ]
        .map(|(name, marker)| {
            let folder = world.root().join(name);
            fs::create_dir(&folder).unwrap();
            if let Some(marker) = marker {
                fs::write(folder.join(".forge-records"), marker).unwrap();
            }
            world.person().in_directory(folder)
        });
        for project in ["api", "web"] {
            callers[0].json(&["project", "add", project]);
        }
        Self {
            _world: world,
            callers,
        }
    }
}

fn id(record: &Value) -> String {
    record["id"].as_u64().unwrap().to_string()
}

fn ids(answer: &Value) -> BTreeSet<String> {
    let records = answer["records"].as_array().unwrap();
    records
        .iter()
        .map(|entry| id(entry.get("record").unwrap_or(entry)))
        .collect()
}

#[test]
fn every_folder_shows_and_opens_on_the_same_board() {
    let places = Places::new();
    let mut opened = BTreeSet::new();
    for caller in &places.callers {
        let before = fs::read_dir(caller.directory()).unwrap().count();
        for scope in [
            &["--project", "api"][..],
            &["--project", "web"],
            &["--no-projects"],
        ] {
            // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every
            // type opens with `record open --type`.
            let open = ["record", "open", "--type", "task", "--body", "Work"];
            let task = caller.json(&[&open[..], scope].concat());
            assert_eq!(task.get("workspace_id"), None, "{task}");
            opened.insert(id(&task));
        }
        for caller in &places.callers {
            assert_eq!(ids(&caller.json(&["record", "list"])), opened);
            assert_eq!(ids(&caller.json(&["ready"])), opened);
            assert_eq!(
                caller.json(&["project", "list"]),
                json!({"projects": [
                    {"id": "api", "remote_url": null},
                    {"id": "web", "remote_url": null},
                ]})
            );
        }
        // Nothing is written into the folder either.
        assert_eq!(fs::read_dir(caller.directory()).unwrap().count(), before);
    }
}

#[test]
fn records_of_different_projects_can_be_related_in_every_way() {
    let places = Places::new();
    let [caller, ..] = &places.callers;
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`.
    let open = |kind: &str, scope: &[&str]| {
        let open = ["record", "open", "--type", kind, "--body", "Work"];
        id(&caller.json(&[&open[..], scope].concat()))
    };
    let api = open("task", &["--project", "api"]);
    let web = open("task", &["--project", "web"]);
    let none = open("task", &["--no-projects"]);
    let plan = open("spec", &["--project", "api"]);
    let aim = open("initiative", &["--project", "web"]);
    for (from, kind, to) in [
        (&api, "waits-for", &web),
        (&web, "waits-for", &none),
        (&none, "generated-by", &api),
        // Changed by the coordinator's Comment on issue 10: the `default@1` Kind `initiative` is
        // renamed `part-of`.
        (&plan, "part-of", &aim),
    ] {
        let related = caller.json(&["record", "relate", from, "--kind", kind, "--to", to]);
        assert!(
            related["relationships"]
                .as_array()
                .unwrap()
                .iter()
                .any(|link| link["kind"] == kind
                    && link["to_id"] == json!(to.parse::<u64>().unwrap())),
            "{related}"
        );
    }
    caller
        .run(&["record", "start", &api])
        .refused(1, "dependencies-not-done");
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): `--generated-by`
    // is gone from open, and provenance is related afterwards.
    let made = id(&caller.json(&[
        "record",
        "open",
        "--type",
        "generic",
        "--body",
        "From both",
        "--project",
        "web",
        "--project",
        "api",
    ]));
    for source in [&api, &none] {
        caller.json(&[
            "record",
            "relate",
            &made,
            "--kind",
            "generated-by",
            "--to",
            source,
        ]);
    }
    let made = caller.json(&["record", "show", &made]);
    assert_eq!(made["project_scope"], json!(["api", "web"]));
    assert_eq!(made["relationships"].as_array().unwrap().len(), 2);
}

#[test]
fn a_project_named_with_a_workspace_is_refused_with_the_id_rule() {
    let places = Places::new();
    let [caller, ..] = &places.callers;
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`.
    let map = id(&caller.json(&[
        "record",
        "open",
        "--type",
        "wayfinder",
        "--body",
        "Map",
        "--project",
        "api",
    ]));
    let open = |record_type: &'static str| ["record", "open", "--type", record_type, "--body", "x"];
    let (task, spec, generic, wayfinder, initiative) = (
        open("task"),
        open("spec"),
        open("generic"),
        open("wayfinder"),
        open("initiative"),
    );
    let under = |record_type: &'static str| {
        [
            "record",
            "open",
            "--type",
            record_type,
            "--under",
            map.as_str(),
            "--body",
            "x",
        ]
    };
    let (task_under, grilling) = (under("task"), under("grilling"));
    let opens: Vec<Vec<&str>> = [
        &task[..],
        &spec,
        &generic,
        &wayfinder,
        &initiative,
        &task_under,
        &grilling,
    ]
    .iter()
    .map(|open| [&open[..], &["--project", "factory/api"]].concat())
    .collect();
    for command in [
        &["project", "add", "factory/api"][..],
        &["project", "remove", "factory/api"],
        &["project", "edit", "factory/api", "--clear-remote-url"],
        &["record", "list", "--project", "factory/api"],
        &["ready", "--project", "factory/api"],
    ]
    .into_iter()
    .chain(opens.iter().map(Vec::as_slice))
    {
        let message = caller
            .run(&[command, &["--json"]].concat())
            .refused_json(1, "invalid-id");
        assert_eq!(
            message,
            "\"factory/api\" is no Project Id: an id has 1 to 64 ASCII letters, digits, '-' and '_', and starts with a letter or digit.",
            "{command:?}"
        );
    }
    assert_eq!(ids(&caller.json(&["record", "list"])), [map].into());
}

#[test]
fn the_commands_and_flag_about_workspaces_are_gone() {
    let places = Places::new();
    let [caller, ..] = &places.callers;
    for args in [
        &["here"][..],
        &["workspace", "list"],
        &["workspace", "add", "factory"],
        &["workspace", "link", "factory"],
        &["record", "list", "--workspace", "factory"],
        &["--workspace", "factory", "project", "list"],
    ] {
        caller.run(args).refused(2, "usage");
    }
}
