//! Projects in the store: ids, unique on the one board, and removed while no Record is scoped to
//! them.
use forge_records_app::{NewRecord, Project, ProjectRepository, RecordRepository, RecordType};
use forge_records_store::SqliteStore;

fn project(id: &str) -> Project {
    Project {
        id: id.parse().unwrap(),
        remote_url: None,
    }
}

#[test]
fn registrations_survive_reopen_in_id_order() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    let store = SqliteStore::open(&path).unwrap();
    for id in ["web", "api"] {
        store.add_project(&project(id)).unwrap();
    }
    drop(store);
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.projects().unwrap(), [project("api"), project("web")]);
}

#[test]
fn adding_the_same_facts_again_is_a_no_op_and_other_facts_are_refused() {
    let store = SqliteStore::in_memory().unwrap();
    let mut api = project("api");
    api.remote_url = Some("git@example.test:Api.git".into());
    assert!(store.add_project(&api).unwrap().added);
    let again = store.add_project(&api).unwrap();
    assert!(!again.added);
    assert_eq!(again.project, api);
    for remote_url in [None, Some("git@example.test:Other.git".into())] {
        let other = Project {
            remote_url,
            ..api.clone()
        };
        assert_eq!(
            store.add_project(&other).unwrap_err().code,
            "project-exists"
        );
    }
    assert_eq!(store.projects().unwrap(), [api]);
}

#[test]
fn removal_is_refused_while_a_record_has_the_project_in_its_scope() {
    let store = SqliteStore::in_memory().unwrap();
    for id in ["api", "web"] {
        store.add_project(&project(id)).unwrap();
    }
    store
        .open_record(&NewRecord {
            // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): one
            // open for every type, with its type, an optional scope and an optional parent.
            record_type: RecordType::new("generic").unwrap(),
            body: "Kept".into(),
            project_scope: Some(vec!["api".parse().unwrap()]),
            parent: None,
        })
        .unwrap();
    store.remove_project(&"web".parse().unwrap()).unwrap();
    for (id, code) in [("api", "project-in-use"), ("web", "project-not-found")] {
        assert_eq!(
            store.remove_project(&id.parse().unwrap()).unwrap_err().code,
            code
        );
    }
    assert_eq!(store.projects().unwrap(), [project("api")]);
}
