//! Waits-For is the only prerequisite link, through the real daemon and CLI: old kind names
//! are unknown Kinds, links change only while the waiting Record is Open, each change is
//! logged on both Records, and `ready` lists exactly what `start` accepts.
use crate::support::Board;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const OLD_KINDS: [&str; 3] = ["builds-on", "depends-on", "ordering-only-depends-on"];

impl Board {
    fn refused_relate(&self, verb: &str, from: &str, to: &str) -> String {
        self.refused(&["record", verb, from, "--kind", "waits-for", "--to", to])
    }

    /// Writes the store behind the daemon's back, for states the CLI cannot reach.
    fn sql(&self, sql: &str) {
        let c = rusqlite::Connection::open(self.world.database()).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        c.execute_batch(sql).unwrap();
    }

    fn ready(&self, extra: &[&str]) -> Vec<Value> {
        let mut args = vec!["ready", "--planning", "--include-hitl"];
        args.extend_from_slice(extra);
        self.json(&args)["records"].as_array().unwrap().clone()
    }
}

fn method_not_found(error: &jsonrpsee::core::client::Error) -> bool {
    matches!(error, jsonrpsee::core::client::Error::Call(error)
        if error.code() == jsonrpsee::types::error::METHOD_NOT_FOUND_CODE)
}

// Changed: the special message for the old kinds is dropped, and they are ordinary `unknown-kind`
// errors.
#[test]
fn the_old_prerequisite_kinds_are_unknown_kinds() {
    let world = Board::new();
    let prerequisite = world.task("Prerequisite");
    let waiting = world.task("Waits");
    for kind in OLD_KINDS {
        for verb in ["relate", "unrelate"] {
            let refused = world.refused(&[
                "record",
                verb,
                &waiting,
                "--kind",
                kind,
                "--to",
                &prerequisite,
            ]);
            assert!(
                refused.starts_with(&format!(
                    "forge-records: unknown-kind: default@1 has no Kind {kind};"
                )),
                "{kind}: {refused}"
            );
        }
        for method in ["record_relate", "record_unrelate"] {
            let error = world.rpc(
                method,
                json!({"from_id": waiting.parse::<u64>().unwrap(),
                        "to_id": prerequisite.parse::<u64>().unwrap(), "kind": kind}),
            );
            assert!(
                error.to_string().contains("unknown-kind"),
                "{kind}: {error}"
            );
        }
    }
    assert!(
        world.show(&waiting)["relationships"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    world.stop();
}

#[test]
fn a_prerequisite_link_changes_only_while_the_waiting_record_is_open() {
    let world = Board::new();
    let first = world.task("First");
    let second = world.task("Second");
    let other = world.task("Other");

    // Changed: every Behaviour refuses cycles with `relationship-cycle`, and a link to itself is
    // one.
    let refused = world.refused_relate("relate", &second, &second);
    assert!(refused.contains("relationship-cycle"), "{refused}");
    world.relate(&second, &first);
    let refused = world.refused_relate("relate", &second, &first);
    assert!(refused.contains("duplicate-relationship"), "{refused}");
    let refused = world.refused_relate("relate", &first, &second);
    assert!(refused.contains("relationship-cycle"), "{refused}");
    let spec = world.spec("Spec");
    // Changed: `invalid-relationship` becomes `pair-not-allowed`.
    let refused = world.refused_relate("relate", &first, &spec);
    assert!(refused.contains("pair-not-allowed"), "{refused}");

    world.json(&["record", "done", &first, "--message", "Done"]);
    world.start(&second);
    for verb in ["relate", "unrelate"] {
        let refused = world.refused_relate(verb, &second, &other);
        assert!(refused.contains("blocked-record-not-open"), "{refused}");
    }
    let refused = world.refused_relate("unrelate", &second, &first);
    assert!(refused.contains("blocked-record-not-open"), "{refused}");

    // The path for a blocker found mid-work: reopen, then relate.
    world.json(&["record", "reopen", &second, "--message", "Found a blocker"]);
    world.relate(&second, &other);
    world.json(&[
        "record",
        "unrelate",
        &second,
        "--kind",
        "waits-for",
        "--to",
        &first,
    ]);

    world.json(&["record", "done", &second, "--message", "Not needed"]);
    let refused = world.refused_relate("unrelate", &second, &other);
    assert!(refused.contains("blocked-record-not-open"), "{refused}");

    // A started or Done parent Spec does not freeze its Open Tasks' links.
    let plan = world.spec("Plan");
    let one = world.under_spec(&plan, "One");
    let two = world.under_spec(&plan, "Two");
    world.start(&plan);
    world.relate(&two, &one);
    world.sql(&format!(
        "UPDATE records SET status = 'done' WHERE id = {plan}"
    ));
    assert_eq!(world.status(&plan), "done");
    world.json(&[
        "record",
        "unrelate",
        &two,
        "--kind",
        "waits-for",
        "--to",
        &one,
    ]);
    world.relate(&two, &one);
    world.stop();
}

#[test]
fn each_link_change_logs_waits_for_on_both_records_and_posts_no_comment() {
    let world = Board::new();
    let prerequisite = world.task("Prerequisite");
    let waiting = world.task("Waits");
    let shown = world.relate(&waiting, &prerequisite);
    assert_eq!(shown["relationships"][0]["kind"], "waits-for");
    world.json(&[
        "record",
        "unrelate",
        &waiting,
        "--kind",
        "waits-for",
        "--to",
        &prerequisite,
    ]);
    for (record, other) in [(&waiting, &prerequisite), (&prerequisite, &waiting)] {
        let other: u64 = other.parse().unwrap();
        let changes: Vec<(String, Value, Value)> = world
            .updates(record)
            .into_iter()
            .filter(|u| u["kind"].as_str().unwrap().starts_with("relationship-"))
            .map(|u| {
                (
                    u["kind"].as_str().unwrap().to_owned(),
                    u["relationship_kind"].clone(),
                    u["related_record_id"].clone(),
                )
            })
            .collect();
        assert_eq!(
            changes,
            [
                (
                    "relationship-removed".into(),
                    json!("waits-for"),
                    json!(other)
                ),
                (
                    "relationship-added".into(),
                    json!("waits-for"),
                    json!(other)
                ),
            ],
            "Record {record}"
        );
        let comments = world.json(&["record", "comments", record]);
        assert_eq!(comments["comments"], json!([]), "Record {record}");
    }
    world.stop();
}

#[test]
fn ready_lists_exactly_what_start_accepts() {
    let world = Board::new();
    let done = world.task("Done prerequisite");
    world.json(&["record", "done", &done, "--message", "Done"]);
    let unfinished = world.task("Unfinished prerequisite");
    let after_done = world.task("After a Done prerequisite");
    world.relate(&after_done, &done);
    let after_unfinished = world.task("After an unfinished prerequisite");
    world.relate(&after_unfinished, &unfinished);
    // A chain: only direct prerequisites count, so the end of a chain whose middle is
    // Done may start although its first link is unfinished.
    let middle = world.task("Middle of a chain");
    world.relate(&middle, &unfinished);
    world.json(&["record", "done", &middle, "--message", "Done elsewhere"]);
    let end = world.task("End of a chain");
    world.relate(&end, &middle);

    let draft = world.spec("Open Spec");
    let under_draft = world.under_spec(&draft, "Under an Open Spec");
    let started = world.spec("In Progress Spec");
    let under_started = world.under_spec(&started, "Under an In Progress Spec");
    world.start(&started);
    let finished = world.spec("Done Spec");
    let under_finished = world.under_spec(&finished, "Under a Done Spec");
    world.sql(&format!(
        "UPDATE records SET status = 'done', completion_resolution = 'Legacy' WHERE id = {finished}"
    ));
    let generic = world.generic("Generic");

    let listed = world.ready(&["--blocked"]);
    let by_id = |id: &str| {
        listed
            .iter()
            .find(|r| r["record"]["id"] == json!(id.parse::<u64>().unwrap()))
            .unwrap_or_else(|| panic!("Record {id} not listed"))
            .clone()
    };
    assert_eq!(
        by_id(&after_unfinished)["blocked_by"],
        json!([unfinished.parse::<u64>().unwrap()])
    );
    assert_eq!(by_id(&after_done)["blocked_by"], json!([]));
    assert_eq!(by_id(&end)["blocked_by"], json!([]));
    // Changed: the open Draft parent replaces the parent Spec, as `open_draft_parent` with its
    // type.
    assert_eq!(
        by_id(&under_draft)["open_draft_parent"],
        json!({"id": draft.parse::<u64>().unwrap(), "record_type": "spec"})
    );
    assert_eq!(by_id(&under_draft)["blocked_by"], json!([]));
    for id in [&after_done, &under_started, &under_finished] {
        assert_eq!(by_id(id)["open_draft_parent"], Value::Null, "Record {id}");
        assert!(by_id(id).get("execution_blockers").is_none());
    }
    assert!(
        listed
            .iter()
            .all(|r| r["record"]["id"] != json!(generic.parse::<u64>().unwrap()))
    );

    let ready: BTreeSet<u64> = world
        .ready(&[])
        .iter()
        .map(|r| r["record"]["id"].as_u64().unwrap())
        .collect();
    let candidates: Vec<u64> = listed
        .iter()
        .map(|r| r["record"]["id"].as_u64().unwrap())
        .collect();
    assert!(candidates.len() > ready.len(), "{candidates:?} {ready:?}");
    // Tasks first: starting one makes nothing Done, so no other answer changes.
    let mut accepted = BTreeSet::new();
    for record_type in ["task", "spec"] {
        for item in listed
            .iter()
            .filter(|r| r["record"]["record_type"] == record_type)
        {
            let id = item["record"]["id"].as_u64().unwrap();
            if world
                .forge(&["record", "start", &id.to_string()])
                .status
                .success()
            {
                accepted.insert(id);
            }
        }
    }
    assert_eq!(ready, accepted);
    // Generic Records stay unlisted, though `start` takes them.
    world.start(&generic);
    world.stop();
}

/// People read the type of each unfinished prerequisite, and agents its title too.
#[test]
fn ready_names_each_unfinished_prerequisite_by_its_type() {
    let world = Board::new();
    let map = world.open(&[
        "record",
        "open",
        "--type",
        "wayfinder",
        "--body",
        "# Map",
        "--no-projects",
    ]);
    let under_map = |record_type: &str, body: &str| {
        world.open(&[
            "record",
            "open",
            "--type",
            record_type,
            "--body",
            body,
            "--under",
            &map,
        ])
    };
    let parser = under_map("task", "# Add the parser\n\nHow.");
    let question = under_map("grilling", "Which ids?\nMore.");
    let finished = under_map("task", "# Finished");
    let waiting = under_map("task", "# Use the parser");
    world.start(&map);
    // Related newest first, and listed by id.
    for prerequisite in [&finished, &question, &parser] {
        world.relate(&waiting, prerequisite);
    }
    world.start(&finished);
    world.done(&finished);

    let listed = String::from_utf8(world.human(&["ready", "--blocked"]).stdout).unwrap();
    assert_eq!(
        listed.lines().collect::<Vec<_>>(),
        [
            format!("task {waiting} (open) blocked by task {parser}, grilling {question}"),
            format!("task {parser} (open)"),
        ]
    );

    let id = |record: &str| record.parse::<u64>().unwrap();
    let blocked = world.json(&["ready", "--blocked"]);
    let entry = &blocked["records"][0];
    assert_eq!(entry["record"]["id"], id(&waiting));
    assert_eq!(entry["blocked_by"], json!([id(&parser), id(&question)]));
    assert_eq!(
        entry["blockers"],
        json!([
            {"id": id(&parser), "record_type": "task", "title": "Add the parser"},
            {"id": id(&question), "record_type": "grilling", "title": "Which ids?"},
        ])
    );
    let unblocked = &blocked["records"][1];
    assert_eq!(unblocked["blocked_by"], json!([]));
    assert_eq!(unblocked["blockers"], json!([]));

    // A refusal still gives only the numbers.
    assert_eq!(
        world
            .caller()
            .run(&["record", "start", &waiting])
            .refused(1, "dependencies-not-done")
            .trim_end(),
        format!("direct prerequisite Records are not Done: {parser}, {question}")
    );
    world.stop();
}

#[test]
fn stacks_are_gone_from_the_cli_and_the_rpc() {
    let world = Board::new();
    let task = world.task("Task");
    let output = world.forge(&["task", "stack", "show", &task]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = world.rpc("record_taskStack", json!({}));
    assert!(method_not_found(&error), "{error}");
    let shown = world.show(&task);
    assert!(shown.get("activity").is_none(), "{shown}");
    world.stop();
}

/// A link as the CLI shows it to people and in JSON.
#[test]
fn a_link_is_shown_by_relate_show_ready_and_updates() {
    let world = Board::new();
    let (from, to) = (world.task("Waits"), world.task("Prerequisite"));
    let related = world.relate(&from, &to);
    assert_eq!(world.show(&from)["relationships"], related["relationships"]);
    let blocked = world.ready(&["--blocked"]);
    assert!(blocked.iter().any(|entry| {
        entry["record"]["id"] == json!(from.parse::<u64>().unwrap())
            && entry["blocked_by"] == json!([to.parse::<u64>().unwrap()])
    }));
    let human = |args: &[&str]| String::from_utf8(world.human(args).stdout).unwrap();
    assert!(
        human(&["record", "show", &from])
            // Changed: a link names both types, and the title of the other end.
            .contains(&format!(
                "Relationship waits-for task {from} -> task {to} (Prerequisite)\n"
            ))
    );
    assert!(human(&["record", "updates", &from]).contains("relationship-added"));
    world.stop();
}
