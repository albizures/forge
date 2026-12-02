//! Waits-For is the only prerequisite link, through the real daemon and CLI: old kind names
//! point to `waits-for`, links change only while the waiting Record is Open, each change is
//! logged on both Records, and `ready` lists exactly what `start` accepts.
#[path = "support/daemon.rs"]
mod daemon;
#[path = "support/world.rs"]
mod world;

use serde_json::{Value, json};
use std::collections::BTreeSet;
use world::World;

const OLD_KINDS: [&str; 3] = ["builds-on", "depends-on", "ordering-only-depends-on"];

impl World {
    async fn refused_relate(&self, verb: &str, from: &str, to: &str) -> String {
        self.refused(&["record", verb, from, "--kind", "waits-for", "--to", to])
            .await
    }

    /// Writes the store behind the daemon's back, for states the CLI cannot reach.
    fn sql(&self, sql: &str) {
        let c = rusqlite::Connection::open(self.root.path().join("store.sqlite")).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        c.execute_batch(sql).unwrap();
    }

    async fn ready(&self, extra: &[&str]) -> Vec<Value> {
        let mut args = vec!["ready", "--planning", "--include-hitl"];
        args.extend_from_slice(extra);
        self.json(&args).await["records"]
            .as_array()
            .unwrap()
            .clone()
    }
}

fn method_not_found(error: &jsonrpsee::core::client::Error) -> bool {
    matches!(error, jsonrpsee::core::client::Error::Call(error)
        if error.code() == jsonrpsee::types::error::METHOD_NOT_FOUND_CODE)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_old_prerequisite_kinds_are_refused_with_a_pointer_to_waits_for() {
    let world = World::new().await;
    let prerequisite = world.task("Prerequisite").await;
    let waiting = world.task("Waits").await;
    for kind in OLD_KINDS {
        for verb in ["relate", "unrelate"] {
            let output = world
                .forge(&[
                    "record",
                    verb,
                    &waiting,
                    "--kind",
                    kind,
                    "--to",
                    &prerequisite,
                ])
                .await;
            assert!(!output.status.success(), "{kind}: {output:?}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("waits-for"), "{kind}: {stderr}");
        }
        for method in ["record_relate", "record_unrelate"] {
            let error = world
                .rpc(
                    method,
                    json!({"workspace": "test", "from_id": waiting.parse::<u64>().unwrap(),
                        "to_id": prerequisite.parse::<u64>().unwrap(), "kind": kind}),
                )
                .await;
            assert!(error.to_string().contains("waits-for"), "{kind}: {error}");
        }
    }
    assert!(
        world.show(&waiting).await["relationships"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_prerequisite_link_changes_only_while_the_waiting_record_is_open() {
    let world = World::new().await;
    let first = world.task("First").await;
    let second = world.task("Second").await;
    let other = world.task("Other").await;

    let refused = world.refused_relate("relate", &second, &second).await;
    assert!(refused.contains("invalid-relationship"), "{refused}");
    world.relate(&second, &first).await;
    let refused = world.refused_relate("relate", &second, &first).await;
    assert!(refused.contains("duplicate-relationship"), "{refused}");
    let refused = world.refused_relate("relate", &first, &second).await;
    assert!(refused.contains("relationship-cycle"), "{refused}");
    let spec = world.spec("Spec").await;
    let refused = world.refused_relate("relate", &first, &spec).await;
    assert!(refused.contains("invalid-relationship"), "{refused}");

    world
        .json(&["record", "done", &first, "--message", "Done"])
        .await;
    world.start(&second).await;
    for verb in ["relate", "unrelate"] {
        let refused = world.refused_relate(verb, &second, &other).await;
        assert!(refused.contains("blocked-record-not-open"), "{refused}");
    }
    let refused = world.refused_relate("unrelate", &second, &first).await;
    assert!(refused.contains("blocked-record-not-open"), "{refused}");

    // The path for a blocker found mid-work: reopen, then relate.
    world
        .json(&["record", "reopen", &second, "--message", "Found a blocker"])
        .await;
    world.relate(&second, &other).await;
    world
        .json(&[
            "record",
            "unrelate",
            &second,
            "--kind",
            "waits-for",
            "--to",
            &first,
        ])
        .await;

    world
        .json(&["record", "done", &second, "--message", "Not needed"])
        .await;
    let refused = world.refused_relate("unrelate", &second, &other).await;
    assert!(refused.contains("blocked-record-not-open"), "{refused}");

    // A started or Done parent Spec does not freeze its Open Tasks' links.
    let plan = world.spec("Plan").await;
    let one = world.under_spec(&plan, "One").await;
    let two = world.under_spec(&plan, "Two").await;
    world.start(&plan).await;
    world.relate(&two, &one).await;
    world.sql(&format!(
        "UPDATE records SET status = 'done' WHERE id = {plan}"
    ));
    assert_eq!(world.status(&plan).await, "done");
    world
        .json(&[
            "record",
            "unrelate",
            &two,
            "--kind",
            "waits-for",
            "--to",
            &one,
        ])
        .await;
    world.relate(&two, &one).await;
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_link_change_logs_waits_for_on_both_records_and_posts_no_comment() {
    let world = World::new().await;
    let prerequisite = world.task("Prerequisite").await;
    let waiting = world.task("Waits").await;
    let shown = world.relate(&waiting, &prerequisite).await;
    assert_eq!(shown["relationships"][0]["kind"], "waits-for");
    world
        .json(&[
            "record",
            "unrelate",
            &waiting,
            "--kind",
            "waits-for",
            "--to",
            &prerequisite,
        ])
        .await;
    for (record, other) in [(&waiting, &prerequisite), (&prerequisite, &waiting)] {
        let other: u64 = other.parse().unwrap();
        let changes: Vec<(String, Value, Value)> = world
            .updates(record)
            .await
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
        let comments = world.json(&["record", "comments", record]).await;
        assert_eq!(comments["comments"], json!([]), "Record {record}");
    }
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ready_lists_exactly_what_start_accepts() {
    let world = World::new().await;
    let done = world.task("Done prerequisite").await;
    world
        .json(&["record", "done", &done, "--message", "Done"])
        .await;
    let unfinished = world.task("Unfinished prerequisite").await;
    let after_done = world.task("After a Done prerequisite").await;
    world.relate(&after_done, &done).await;
    let after_unfinished = world.task("After an unfinished prerequisite").await;
    world.relate(&after_unfinished, &unfinished).await;
    // A chain: only direct prerequisites count, so the end of a chain whose middle is
    // Done may start although its first link is unfinished.
    let middle = world.task("Middle of a chain").await;
    world.relate(&middle, &unfinished).await;
    world
        .json(&["record", "done", &middle, "--message", "Done elsewhere"])
        .await;
    let end = world.task("End of a chain").await;
    world.relate(&end, &middle).await;

    let draft = world.spec("Open Spec").await;
    let under_draft = world.under_spec(&draft, "Under an Open Spec").await;
    let started = world.spec("In Progress Spec").await;
    let under_started = world
        .under_spec(&started, "Under an In Progress Spec")
        .await;
    world.start(&started).await;
    let finished = world.spec("Done Spec").await;
    let under_finished = world.under_spec(&finished, "Under a Done Spec").await;
    world.sql(&format!(
        "UPDATE records SET status = 'done', completion_resolution = 'Legacy' WHERE id = {finished}"
    ));
    let generic = world.generic("Generic").await;

    let listed = world.ready(&["--blocked"]).await;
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
    assert_eq!(
        by_id(&under_draft)["open_parent_spec"],
        json!(draft.parse::<u64>().unwrap())
    );
    assert_eq!(by_id(&under_draft)["blocked_by"], json!([]));
    for id in [&after_done, &under_started, &under_finished] {
        assert_eq!(by_id(id)["open_parent_spec"], Value::Null, "Record {id}");
        assert!(by_id(id).get("execution_blockers").is_none());
    }
    assert!(
        listed
            .iter()
            .all(|r| r["record"]["id"] != json!(generic.parse::<u64>().unwrap()))
    );

    let ready: BTreeSet<u64> = world
        .ready(&[])
        .await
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
                .await
                .status
                .success()
            {
                accepted.insert(id);
            }
        }
    }
    assert_eq!(ready, accepted);
    // Generic Records stay unlisted, though `start` takes them.
    world.start(&generic).await;
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stacks_are_gone_from_the_cli_and_the_rpc() {
    let world = World::new().await;
    let task = world.task("Task").await;
    let output = world.forge(&["task", "stack", "show", &task]).await;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = world.rpc("record_taskStack", json!({})).await;
    assert!(method_not_found(&error), "{error}");
    let shown = world.show(&task).await;
    assert!(shown.get("activity").is_none(), "{shown}");
    world.stop().await;
}
