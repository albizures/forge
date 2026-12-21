//! Records in the store: what may be linked, scoped and opened together, and that a refusal leaves
//! nothing behind.
use forge_records_app::{
    Application, NewRecord, NewTypedRecord, Project, ProjectRepository, Record, RecordListFilter,
    RecordRelationshipKind, RecordRepository, RecordType,
};
use forge_records_store::SqliteStore;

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

fn open(store: &SqliteStore, record_type: RecordType, projects: &[&str]) -> Record {
    store
        .open_typed_record(&NewTypedRecord {
            record_type,
            body: "work".into(),
            project_scope: projects.iter().map(|id| id.parse().unwrap()).collect(),
            generated_by_ids: vec![],
        })
        .unwrap()
}

#[test]
fn waits_for_spec_completion_unblocks_without_starting_and_lifecycle_edits_fail() {
    use forge_records_app::{RecordRelationshipKind::WaitsFor, RecordStatus};
    let store = store();
    let blocked = open(&store, RecordType::Spec, &["api"]);
    let prerequisite = open(&store, RecordType::Spec, &["api"]);
    store
        .relate_records(blocked.id, prerequisite.id, WaitsFor)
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
            .unrelate_records(blocked.id, prerequisite.id, WaitsFor)
            .is_err()
    );
    assert_eq!(store.show_record(blocked.id).unwrap(), before);
    assert_eq!(store.list_record_updates(blocked.id).unwrap(), updates);
    store.done_record(blocked.id, None).unwrap();
    assert!(
        store
            .relate_records(blocked.id, prerequisite.id, WaitsFor)
            .is_err()
    );
}

#[test]
fn waits_for_preserves_endpoint_and_project_scope_eligibility() {
    use RecordType::{Generic, Grilling, Spec, Task, Wayfinder};
    use forge_records_app::RecordRelationshipKind::WaitsFor;
    let store = store();
    let open = |kind, scope: &[&str]| {
        let scope = scope.iter().map(|id| id.parse().unwrap()).collect();
        if kind == RecordType::Grilling {
            let map = store
                .open_typed_record(&NewTypedRecord {
                    record_type: RecordType::Wayfinder,
                    body: "decision map".into(),
                    project_scope: scope,
                    generated_by_ids: vec![],
                })
                .unwrap();
            store
                .open_grilling_under_wayfinder("decision", map.id, None, vec![])
                .unwrap()
        } else if kind == Generic {
            store
                .open_record(&NewRecord {
                    body: "generic work".into(),
                    project_scope: scope,
                    generated_by_ids: vec![],
                })
                .unwrap()
        } else {
            store
                .open_typed_record(&NewTypedRecord {
                    record_type: kind,
                    body: "work".into(),
                    project_scope: scope,
                    generated_by_ids: vec![],
                })
                .unwrap()
        }
    };
    for (from_kind, from_scope, to_kind, to_scope, allowed) in [
        (Task, vec![], Task, vec![], true),
        (Task, vec!["api"], Task, vec!["web"], true),
        (Task, vec![], Task, vec!["api"], true),
        (Spec, vec!["api"], Spec, vec!["web"], true),
        (Task, vec![], Grilling, vec![], true),
        (Task, vec!["api"], Grilling, vec!["api", "web"], true),
        (Task, vec!["web"], Grilling, vec!["api"], false),
        (Task, vec![], Grilling, vec!["api"], false),
        (Task, vec!["api"], Grilling, vec![], false),
        (Grilling, vec![], Task, vec![], false),
        (Task, vec!["api"], Spec, vec!["api"], false),
        (Generic, vec![], Task, vec![], false),
        (Task, vec![], Wayfinder, vec![], false),
    ] {
        let from = open(from_kind, &from_scope);
        let to = open(to_kind, &to_scope);
        let updates = store.list_record_updates(from.id).unwrap();
        assert_eq!(
            store.relate_records(from.id, to.id, WaitsFor).is_ok(),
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
                WaitsFor
            );
            store.unrelate_records(from.id, to.id, WaitsFor).unwrap();
        } else {
            assert_eq!(store.show_record(from.id).unwrap(), from);
            assert_eq!(store.list_record_updates(from.id).unwrap(), updates);
        }
    }
}

#[test]
fn every_record_kind_takes_its_scope_and_links_locally_and_across_projects() {
    let store = store();
    let map = open(&store, RecordType::Wayfinder, &["api"]);
    let task = store
        .open_task_under_wayfinder("task", map.id, None, vec![])
        .unwrap();
    let grilling = store
        .open_grilling_under_wayfinder("decision", map.id, None, vec![])
        .unwrap();
    for record in [&map, &task, &grilling] {
        assert_eq!(record.project_scope, ["api".parse().unwrap()]);
    }
    let other = open(&store, RecordType::Task, &["web"]);
    for to in [grilling.id, other.id] {
        store
            .relate_records(task.id, to, RecordRelationshipKind::WaitsFor)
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
    let initiative = open(&store, RecordType::Initiative, &["web"]);
    let alternative = open(&store, RecordType::Initiative, &[]);
    let map = open(&store, RecordType::Wayfinder, &[]);
    let spec = open(&store, RecordType::Spec, &["api"]);
    for member in [&spec, &map] {
        store
            .relate_records(member.id, initiative.id, RecordRelationshipKind::PartOf)
            .unwrap();
    }
    let updates = store.list_record_updates(spec.id).unwrap();
    assert_eq!(
        store
            .relate_records(spec.id, alternative.id, RecordRelationshipKind::PartOf)
            .unwrap_err()
            .code,
        "initiative-already-attached"
    );
    assert_eq!(store.list_record_updates(spec.id).unwrap(), updates);
    store
        .unrelate_records(map.id, initiative.id, RecordRelationshipKind::PartOf)
        .unwrap();
    store
        .relate_records(map.id, alternative.id, RecordRelationshipKind::PartOf)
        .unwrap();
}

#[test]
fn readiness_and_planning_cover_the_whole_board() {
    let store = store();
    let app = Application::new(Box::new(store.clone()));
    let map = app.open_wayfinder("Projectless planning", vec![]).unwrap();
    let task = app
        .open_task_under_wayfinder("blocked", map.id, None, vec![])
        .unwrap();
    let decision = app
        .open_grilling_under_wayfinder("decision", map.id, None, vec![])
        .unwrap();
    assert!(task.project_scope.is_empty());
    assert!(decision.project_scope.is_empty());
    let other = app
        .open_task("another Project", Some("web".parse().unwrap()))
        .unwrap();
    app.relate_records(task.id, decision.id, RecordRelationshipKind::WaitsFor)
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
    for record_type in [
        RecordType::Spec,
        RecordType::Task,
        RecordType::Wayfinder,
        RecordType::Grilling,
        RecordType::Initiative,
    ] {
        open(&store, record_type, &["api"]);
        let before = store.list_records(&all()).unwrap();
        for (project, generator, code) in [
            ("nowhere", None, "project-not-found"),
            ("api", Some(999), "record-not-found"),
        ] {
            let refused = store.open_typed_record(&NewTypedRecord {
                record_type,
                body: "work".into(),
                project_scope: vec![project.parse().unwrap()],
                generated_by_ids: generator.into_iter().collect(),
            });
            assert_eq!(refused.unwrap_err().code, code, "{record_type:?}");
        }
        assert_eq!(store.list_records(&all()).unwrap(), before);
    }
    let spec = open(&store, RecordType::Spec, &["api"]);
    let updates = store.list_record_updates(spec.id).unwrap();
    assert_eq!(
        store
            .open_task_under_spec("bad provenance", spec.id, vec![999])
            .unwrap_err()
            .code,
        "record-not-found"
    );
    assert_eq!(store.list_record_updates(spec.id).unwrap(), updates);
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
    let first = open(&store, RecordType::Task, &["api"]);
    let second = open(&store, RecordType::Task, &["api"]);
    store
        .relate_records(first.id, second.id, RecordRelationshipKind::WaitsFor)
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
    let initiative = open(&store, RecordType::Initiative, &[]);
    let spec = open(&store, RecordType::Spec, &["api"]);
    let task = store.open_task_under_spec("task", spec.id, vec![]).unwrap();
    store
        .relate_records(spec.id, initiative.id, RecordRelationshipKind::PartOf)
        .unwrap();

    let spec = store.show_record(spec.id).unwrap();

    assert_eq!(spec.scheme, SchemeVersionId::default_1());
    assert_eq!(task.scheme.to_string(), "default@1");
    assert_eq!(
        spec.relationships,
        [
            RecordRelationship {
                kind: RecordRelationshipKind::PartOf,
                behaviour: Behaviour::Group,
                from_id: spec.id,
                to_id: initiative.id,
            },
            RecordRelationship {
                kind: RecordRelationshipKind::ChildOf,
                behaviour: Behaviour::Tree,
                from_id: task.id,
                to_id: spec.id,
            },
        ]
    );
}
