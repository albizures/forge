//! Records in the store: what may be linked, scoped and opened together, and that a refusal leaves
//! nothing behind.
use forge_records_app::{
    Application, NewRecord, Project, ProjectRepository, Record, RecordListFilter,
    RecordRelationshipKind, RecordRepository, RecordType,
};
use forge_records_store::SqliteStore;

/// A Kind by name. Changed by "How do the CLI and RPC open and show custom types?" (issue 08):
/// a Kind is any name the deciding Scheme Version declares, no longer an enum.
fn link(name: &str) -> RecordRelationshipKind {
    RecordRelationshipKind::new(name).unwrap()
}

/// A store with the Projects `api` and `web`.
fn store() -> SqliteStore {
    let store = SqliteStore::in_memory().unwrap();
    for id in ["api", "web"] {
        store
            .add_project(&Project {
                id: id.parse().unwrap(),
                remote_url: None,
            })
            .unwrap();
    }
    store
}

fn all() -> RecordListFilter {
    RecordListFilter {
        scope: None,
        status: None,
        record_type: None,
    }
}

/// A child of `record_type` under `parent`, with its whole scope. Changed by "How do the CLI and RPC open and show custom types?" (issue 08):
/// every type opens through `open_record`, a child with its parent.
fn under(store: &SqliteStore, record_type: &str, body: &str, parent: u64) -> Record {
    store
        .open_record(&NewRecord {
            record_type: RecordType::new(record_type).unwrap(),
            body: body.into(),
            project_scope: None,
            parent: Some(forge_records_app::NewParent {
                id: parent,
                kind: None,
            }),
        })
        .unwrap()
}

// Changed by ADR-0018 (Record Types come from a versioned Record Scheme): a Record Type is a
// validated name, no longer an enum, and a Record carries its type as its version declares it.
// Changed by "How do the CLI and RPC open and show custom types?" (issue 08): one open for every type, with an optional
// scope and an optional parent.
fn open(store: &SqliteStore, record_type: &str, projects: &[&str]) -> Record {
    store
        .open_record(&NewRecord {
            record_type: RecordType::new(record_type).unwrap(),
            body: "work".into(),
            project_scope: Some(projects.iter().map(|id| id.parse().unwrap()).collect()),
            parent: None,
        })
        .unwrap()
}

#[test]
fn waits_for_spec_completion_unblocks_without_starting_and_lifecycle_edits_fail() {
    use forge_records_app::RecordStatus;
    let store = store();
    let blocked = open(&store, "spec", &["api"]);
    let prerequisite = open(&store, "spec", &["api"]);
    store
        .relate_records(blocked.id, prerequisite.id, link("waits-for"))
        .unwrap();
    assert!(store.start_record(blocked.id).is_err());
    store.start_record(prerequisite.id).unwrap();
    store.done_record(prerequisite.id, None).unwrap();
    assert_eq!(
        store.show_record(blocked.id).unwrap().status,
        RecordStatus::Open
    );
    store.start_record(blocked.id).unwrap();
    let before = store.show_record(blocked.id).unwrap();
    let updates = store.list_record_updates(blocked.id).unwrap();
    assert!(
        store
            .unrelate_records(blocked.id, prerequisite.id, link("waits-for"))
            .is_err()
    );
    assert_eq!(store.show_record(blocked.id).unwrap(), before);
    assert_eq!(store.list_record_updates(blocked.id).unwrap(), updates);
    store.done_record(blocked.id, None).unwrap();
    assert!(
        store
            .relate_records(blocked.id, prerequisite.id, link("waits-for"))
            .is_err()
    );
}

#[test]
fn waits_for_preserves_endpoint_and_project_scope_eligibility() {
    // Changed by ADR-0018 (Record Types come from a versioned Record Scheme): a Record Type is a
    // validated name, no longer an enum, and a Record carries its type as its version declares it.

    let store = store();
    let open = |kind, scope: &[&str]| {
        let scope = scope.iter().map(|id| id.parse().unwrap()).collect();
        if kind == "grilling" {
            let map = store
                .open_record(&NewRecord {
                    record_type: RecordType::new("wayfinder").unwrap(),
                    body: "decision map".into(),
                    project_scope: Some(scope),
                    parent: None,
                })
                .unwrap();
            under(&store, "grilling", "decision", map.id)
        } else if kind == "generic" {
            store
                .open_record(&NewRecord {
                    record_type: RecordType::new("generic").unwrap(),
                    body: "generic work".into(),
                    project_scope: Some(scope),
                    parent: None,
                })
                .unwrap()
        } else {
            store
                .open_record(&NewRecord {
                    record_type: RecordType::new(kind).unwrap(),
                    body: "work".into(),
                    project_scope: Some(scope),
                    parent: None,
                })
                .unwrap()
        }
    };
    for (from_kind, from_scope, to_kind, to_scope, allowed) in [
        ("task", vec![], "task", vec![], true),
        ("task", vec!["api"], "task", vec!["web"], true),
        ("task", vec![], "task", vec!["api"], true),
        ("spec", vec!["api"], "spec", vec!["web"], true),
        ("task", vec![], "grilling", vec![], true),
        ("task", vec!["api"], "grilling", vec!["api", "web"], true),
        ("task", vec!["web"], "grilling", vec!["api"], false),
        ("task", vec![], "grilling", vec!["api"], false),
        ("task", vec!["api"], "grilling", vec![], false),
        ("grilling", vec![], "task", vec![], false),
        ("task", vec!["api"], "spec", vec!["api"], false),
        ("generic", vec![], "task", vec![], false),
        ("task", vec![], "wayfinder", vec![], false),
    ] {
        let from = open(from_kind, &from_scope);
        let to = open(to_kind, &to_scope);
        let updates = store.list_record_updates(from.id).unwrap();
        assert_eq!(
            store
                .relate_records(from.id, to.id, link("waits-for"))
                .is_ok(),
            allowed,
            "{from_kind:?} {from_scope:?} -> {to_kind:?} {to_scope:?}"
        );
        if allowed {
            assert_eq!(
                store
                    .show_record(from.id)
                    .unwrap()
                    .relationships
                    .iter()
                    .find(|r| r.to_id == to.id)
                    .unwrap()
                    .kind,
                link("waits-for")
            );
            store
                .unrelate_records(from.id, to.id, link("waits-for"))
                .unwrap();
        } else {
            assert_eq!(store.show_record(from.id).unwrap(), from);
            assert_eq!(store.list_record_updates(from.id).unwrap(), updates);
        }
    }
}

#[test]
fn every_record_kind_takes_its_scope_and_links_locally_and_across_projects() {
    let store = store();
    let map = open(&store, "wayfinder", &["api"]);
    let task = under(&store, "task", "task", map.id);
    let grilling = under(&store, "grilling", "decision", map.id);
    for record in [&map, &task, &grilling] {
        assert_eq!(record.project_scope, ["api".parse().unwrap()]);
    }
    let other = open(&store, "task", &["web"]);
    for to in [grilling.id, other.id] {
        store
            .relate_records(task.id, to, link("waits-for"))
            .unwrap();
    }
    assert_eq!(
        store.start_record(task.id).unwrap_err().code,
        "dependencies-not-done"
    );
    for id in [grilling.id, other.id, task.id] {
        store.start_record(id).unwrap();
        store.done_record(id, Some("done")).unwrap();
    }
}

#[test]
fn a_record_belongs_to_at_most_one_initiative_whatever_their_projects() {
    let store = store();
    let initiative = open(&store, "initiative", &["web"]);
    let alternative = open(&store, "initiative", &[]);
    let map = open(&store, "wayfinder", &[]);
    let spec = open(&store, "spec", &["api"]);
    for member in [&spec, &map] {
        store
            .relate_records(member.id, initiative.id, link("part-of"))
            .unwrap();
    }
    let updates = store.list_record_updates(spec.id).unwrap();
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08):
    // `initiative-already-attached` becomes `group-already-set`.
    assert_eq!(
        store
            .relate_records(spec.id, alternative.id, link("part-of"))
            .unwrap_err()
            .code,
        "group-already-set"
    );
    assert_eq!(store.list_record_updates(spec.id).unwrap(), updates);
    store
        .unrelate_records(map.id, initiative.id, link("part-of"))
        .unwrap();
    store
        .relate_records(map.id, alternative.id, link("part-of"))
        .unwrap();
}

#[test]
fn readiness_and_planning_cover_the_whole_board() {
    let store = store();
    let app = Application::new(Box::new(store.clone()));
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): every type opens through
    // one `open_record`.
    let new = |record_type: &str, body: &str, scope: Option<Vec<&str>>, parent: Option<u64>| {
        app.open_record(NewRecord {
            record_type: RecordType::new(record_type).unwrap(),
            body: body.into(),
            project_scope: scope.map(|scope| scope.iter().map(|id| id.parse().unwrap()).collect()),
            parent: parent.map(|id| forge_records_app::NewParent { id, kind: None }),
        })
        .unwrap()
    };
    let map = new("wayfinder", "Projectless planning", Some(vec![]), None);
    let task = new("task", "blocked", None, Some(map.id));
    let decision = new("grilling", "decision", None, Some(map.id));
    assert!(task.project_scope.is_empty());
    assert!(decision.project_scope.is_empty());
    let other = new("task", "another Project", Some(vec!["web"]), None);
    app.relate_records(task.id, decision.id, link("waits-for"))
        .unwrap();
    let ids = |planning, hitl, blocked| -> Vec<u64> {
        app.ready_records(None, planning, hitl, blocked)
            .unwrap()
            .into_iter()
            .map(|item| item.record.id)
            .collect()
    };
    assert_eq!(ids(false, false, false), [other.id]);
    assert_eq!(ids(false, false, true), [other.id, task.id]);
    assert_eq!(ids(true, true, false), [other.id, decision.id, map.id]);
    app.start_record(decision.id).unwrap();
    app.done_record(decision.id, Some("decided")).unwrap();
    assert_eq!(ids(false, false, false), [other.id, task.id]);
}

#[test]
fn every_record_kind_rejects_unknown_scope_and_provenance_without_partial_writes() {
    let store = store();
    // Changed by "What can a record type configure?" (issue 04): a Grilling is Parent Required
    // on default@1, so it never opens alone; it is refused before its scope is read.
    let refused = store.open_record(&NewRecord {
        record_type: RecordType::new("grilling").unwrap(),
        body: "work".into(),
        project_scope: Some(vec!["nowhere".parse().unwrap()]),
        parent: None,
    });
    assert_eq!(refused.unwrap_err().code, "parent-required");
    // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): open takes no generators, so
    // a missing parent stands in for a missing generator.
    for record_type in ["spec", "task", "wayfinder", "initiative"] {
        open(&store, record_type, &["api"]);
        let before = store.list_records(&all()).unwrap();
        for (project, parent, code) in [
            ("nowhere", None, "project-not-found"),
            ("api", Some(999), "record-not-found"),
        ] {
            let refused = store.open_record(&NewRecord {
                record_type: RecordType::new(record_type).unwrap(),
                body: "work".into(),
                project_scope: Some(vec![project.parse().unwrap()]),
                parent: parent.map(|id| forge_records_app::NewParent { id, kind: None }),
            });
            assert_eq!(refused.unwrap_err().code, code, "{record_type:?}");
        }
        assert_eq!(store.list_records(&all()).unwrap(), before);
    }
}

/// The database keeps these rules itself, whatever the code above it does.
#[test]
fn a_records_scope_and_a_relationships_ends_never_change() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    let store = SqliteStore::open(&path).unwrap();
    for id in ["api", "web"] {
        store
            .add_project(&Project {
                id: id.parse().unwrap(),
                remote_url: None,
            })
            .unwrap();
    }
    let first = open(&store, "task", &["api"]);
    let second = open(&store, "task", &["api"]);
    store
        .relate_records(first.id, second.id, link("waits-for"))
        .unwrap();
    drop(store);
    let connection = rusqlite::Connection::open(&path).unwrap();
    for change in [
        "UPDATE projects SET id = 'other' WHERE id = 'web'",
        "UPDATE record_projects SET project_id = 'web'",
        "UPDATE record_relationships SET to_id = from_id",
    ] {
        let refused = connection.execute(change, []).unwrap_err();
        assert!(refused.to_string().contains("immutable"), "{refused}");
    }
}

/// Every new Record is pinned to the Current Scheme Version, which a new Board has as `default@1`,
/// and its links are read from the dependent side with their Behaviour.
#[test]
fn a_new_record_is_pinned_to_default_1_and_its_links_carry_their_behaviour() {
    use forge_records_app::{
        RecordRelationship,
        scheme::{Behaviour, SchemeVersionId},
    };
    let store = store();
    let initiative = open(&store, "initiative", &[]);
    let spec = open(&store, "spec", &["api"]);
    let task = under(&store, "task", "task", spec.id);
    store
        .relate_records(spec.id, initiative.id, link("part-of"))
        .unwrap();

    let spec = store.show_record(spec.id).unwrap();

    assert_eq!(spec.scheme, SchemeVersionId::default_1());
    assert_eq!(task.scheme.to_string(), "default@1");
    assert_eq!(
        spec.relationships,
        [
            RecordRelationship {
                kind: link("part-of"),
                behaviour: Behaviour::Group,
                from_id: spec.id,
                to_id: initiative.id,
            },
            RecordRelationship {
                kind: link("child-of"),
                behaviour: Behaviour::Tree,
                from_id: task.id,
                to_id: spec.id,
            },
        ]
    );
}
