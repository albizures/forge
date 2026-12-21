//! `relate` and `unrelate` take any Kind name the deciding Scheme Version declares, and each
//! link is judged by the Kind's pairs and its Behaviour's fixed rules (ADR-0018).
use crate::support::Board;
use serde_json::json;

impl Board {
    fn link(&self, verb: &str, from: &str, kind: &str, to: &str) -> std::process::Output {
        self.forge(&["record", verb, from, "--kind", kind, "--to", to])
    }

    /// Asserts that linking is refused with `word`, and returns the message.
    #[track_caller]
    fn link_refused(&self, verb: &str, from: &str, kind: &str, to: &str, word: &str) -> String {
        self.caller()
            .run(&["record", verb, from, "--kind", kind, "--to", to])
            .refused(1, word)
    }

    #[track_caller]
    fn linked(&self, verb: &str, from: &str, kind: &str, to: &str) {
        let output = self.link(verb, from, kind, to);
        assert!(
            output.status.success(),
            "{verb} {from} {kind} {to}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn an_unknown_kind_is_refused_naming_the_deciding_version_and_its_kinds() {
    let world = Board::new();
    let (from, to) = (world.task("Waits"), world.task("Prerequisite"));
    for kind in [
        "blocks",
        "builds-on",
        "depends-on",
        "ordering-only-depends-on",
    ] {
        for verb in ["relate", "unrelate"] {
            let refused = world.link_refused(verb, &from, kind, &to, "unknown-kind");
            assert_eq!(
                refused,
                format!(
                    "default@1 has no Kind {kind}; its Kinds are child-of, generated-by, part-of, waits-for\n"
                )
            );
        }
    }
    let error = world.rpc(
        "record_relate",
        json!({"from_id": from.parse::<u64>().unwrap(),
                "to_id": to.parse::<u64>().unwrap(), "kind": "blocks"}),
    );
    assert!(error.to_string().contains("unknown-kind"), "{error}");
    world.stop();
}

#[test]
fn a_pair_the_kind_does_not_allow_is_refused() {
    let world = Board::new();
    let (task, spec) = (world.task("Work"), world.spec("Plan"));
    for verb in ["relate", "unrelate"] {
        let refused = world.link_refused(verb, &task, "waits-for", &spec, "pair-not-allowed");
        assert_eq!(refused, "default@1 does not allow task waits-for spec\n");
        let refused = world.link_refused(verb, &spec, "part-of", &task, "pair-not-allowed");
        assert_eq!(refused, "default@1 does not allow spec part-of task\n");
    }
    world.stop();
}

#[test]
fn a_tree_pair_without_relink_is_linked_only_at_open() {
    let world = Board::new();
    let spec = world.spec("Plan");
    let under = world.under_spec(&spec, "Planned");
    let loose = world.task("Loose");
    let refused = world.link_refused("relate", &loose, "child-of", &spec, "link-at-open-only");
    assert_eq!(refused, "default@1 links task child-of spec only at open\n");
    let refused = world.link_refused("unrelate", &under, "child-of", &spec, "link-at-open-only");
    assert_eq!(refused, "default@1 links task child-of spec only at open\n");
    assert_eq!(
        world.show(&under)["relationships"][0]["to_id"],
        json!(spec.parse::<u64>().unwrap())
    );
    world.stop();
}

/// The intended loosening of "What are the relationship behaviours?" (issue 05): a Generic
/// attached to a Task can be detached, and a Generic child's scope may be any subset of its
/// parent's. The tightening: a Done Record never gains a child.
#[test]
fn a_relink_pair_relates_and_unrelates_under_the_tree_rules() {
    let world = Board::new();
    let task = world.task("Work");
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type
    // opens with `record open --type`.
    let generic = world.open(&[
        "record",
        "open",
        "--type",
        "generic",
        "--body",
        "Note",
        "--project",
        "api",
    ]);
    world.linked("relate", &generic, "child-of", &task);
    world.linked("unrelate", &generic, "child-of", &task);

    let projectless = world.generic("Projectless");
    let refused = world.link_refused("relate", &projectless, "child-of", &task, "scope-mismatch");
    assert!(refused.contains("subset"), "{refused}");
    world.json(&["project", "add", "web"]);
    let wide = world.open(&[
        "record",
        "open",
        "--type",
        "generic",
        "--body",
        "Wide",
        "--project",
        "api",
        "--project",
        "web",
    ]);
    world.linked("relate", &generic, "child-of", &wide);
    let leaf = world.open(&[
        "record",
        "open",
        "--type",
        "generic",
        "--body",
        "Leaf",
        "--project",
        "api",
    ]);
    world.linked("relate", &leaf, "child-of", &generic);
    world.linked("unrelate", &generic, "child-of", &wide);
    let refused = world.link_refused("relate", &generic, "child-of", &leaf, "relationship-cycle");
    assert!(refused.contains("cycle"), "{refused}");
    let second = world.link_refused("relate", &leaf, "child-of", &task, "child-already-related");
    assert!(second.contains("one parent"), "{second}");

    world.json(&["record", "done", &task, "--message", "Done"]);
    let late = world.open(&[
        "record",
        "open",
        "--type",
        "generic",
        "--body",
        "Late",
        "--project",
        "api",
    ]);
    let refused = world.link_refused("relate", &late, "child-of", &task, "parent-done");
    assert_eq!(
        refused,
        format!("Record {task} is Done; a Done Record never gains a child\n")
    );
    world.stop();
}

/// `default@2` as stored: `waits-for` and `generated-by` are dropped, and new Kinds take their
/// Behaviours.
const DEFAULT_2: &str = r#"{"scheme":"default",
"types":{
 "generic":{"capabilities":[],"projects":"any","ready":"never","draft":false,"parent-required":false},
 "spec":{"capabilities":[],"projects":"one","ready":"planning","draft":true,"parent-required":false},
 "task":{"capabilities":[],"projects":"at-most-one","ready":"work","draft":false,"parent-required":false}},
"kinds":{
 "child-of":{"behaviour":"tree","pairs":[{"from":"generic","to":"task","relink":true},{"from":"task","to":"spec","relink":false}]},
 "follows":{"behaviour":"group","pairs":[{"from":"task","to":"task"}]},
 "inspired-by":{"behaviour":"origin","pairs":[{"from":"generic","to":"*"}]},
 "needs":{"behaviour":"prerequisite","pairs":[{"from":"task","to":"task","scope":"any"}]}}}"#;

impl Board {
    /// Registers `definition` as `default@2` behind the daemon's back, as `scheme register` will.
    fn register_version_2(&self, definition: &str) {
        let connection = rusqlite::Connection::open(self.world.database()).unwrap();
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        connection
            .execute(
                "INSERT INTO scheme_versions (name, version, registered_at, definition) VALUES ('default', 2, '2026-12-20T00:00:00.000Z', ?1)",
                [definition],
            )
            .unwrap();
    }
}

#[test]
fn custom_kinds_follow_the_rules_of_their_behaviour() {
    let world = Board::new();
    world.register_version_2(DEFAULT_2);
    let (first, second, third) = (
        world.task("First"),
        world.task("Second"),
        world.task("Third"),
    );
    assert_eq!(world.show(&first)["scheme"]["version"], 2);

    let refused = world.link_refused("relate", &first, "waits-for", &second, "unknown-kind");
    assert_eq!(
        refused,
        "default@2 has no Kind waits-for; its Kinds are child-of, follows, inspired-by, needs\n"
    );

    // prerequisite: blocks `start`, acyclic.
    world.linked("relate", &first, "needs", &second);
    let shown = world.show(&first);
    assert_eq!(shown["relationships"][0]["kind"], "needs");
    assert_eq!(shown["relationships"][0]["behaviour"], "prerequisite");
    world
        .caller()
        .run(&["record", "start", &first])
        .refused(1, "dependencies-not-done");
    world.link_refused("relate", &second, "needs", &first, "relationship-cycle");

    // group: one group per member per Kind, acyclic, changes at any status.
    world.linked("relate", &second, "follows", &third);
    let refused = world.link_refused("relate", &second, "follows", &first, "group-already-set");
    assert!(
        refused.starts_with(&format!("Record {second} is already follows task {third}")),
        "{refused}"
    );
    world.link_refused("relate", &third, "follows", &second, "relationship-cycle");
    world.json(&["record", "done", &third, "--message", "Done"]);
    world.linked("unrelate", &second, "follows", &third);
    world.linked("relate", &second, "follows", &third);

    // origin: many-to-many, changes only while the generated Record is Open.
    let note = world.generic("Note");
    world.linked("relate", &note, "inspired-by", &first);
    world.linked("relate", &note, "inspired-by", &second);
    world.start(&note);
    world.link_refused(
        "unrelate",
        &note,
        "inspired-by",
        &first,
        "generated-record-not-open",
    );
    world.stop();
}

#[test]
fn a_link_across_versions_is_judged_by_the_later_version() {
    let world = Board::new();
    let (old, older) = (world.task("Old"), world.task("Older"));
    world.relate(&old, &older);
    world.register_version_2(DEFAULT_2);
    let new = world.task("New");

    // Both on default@1: it decides, and its link still blocks `start`.
    world.linked("unrelate", &old, "waits-for", &older);
    world.linked("relate", &old, "waits-for", &older);
    world
        .caller()
        .run(&["record", "start", &old])
        .refused(1, "dependencies-not-done");
    let refused = world.link_refused("relate", &old, "needs", &older, "unknown-kind");
    assert!(
        refused.starts_with("default@1 has no Kind needs;"),
        "{refused}"
    );

    // Across versions: default@2 decides.
    let refused = world.link_refused("relate", &new, "waits-for", &old, "unknown-kind");
    assert!(
        refused.starts_with("default@2 has no Kind waits-for;"),
        "{refused}"
    );
    world.linked("relate", &old, "follows", &new);
    world.linked("relate", &new, "needs", &older);
    world.stop();
}
