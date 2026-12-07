//! Workspaces in the store: ids only, unique, and removed with their Projects while no Record
//! belongs to them.
use forge_records_app::{
    NewRecord, Project, ProjectRepository, RecordRepository, WorkspaceRepository,
};
use forge_records_store::SqliteStore;

fn project(workspace: &str, slug: &str) -> Project {
    Project {
        workspace_id: workspace.into(),
        slug: slug.into(),
        remote_url: None,
    }
}

#[test]
fn registrations_survive_reopen_in_id_order() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    let store = SqliteStore::open(&path).unwrap();
    store.create_workspace("personal").unwrap();
    store.create_workspace("factory").unwrap();
    drop(store);
    let store = SqliteStore::open(&path).unwrap();
    let ids: Vec<_> = store
        .workspaces()
        .unwrap()
        .into_iter()
        .map(|workspace| workspace.id)
        .collect();
    assert_eq!(ids, ["factory", "personal"]);
    assert_eq!(store.workspace("factory").unwrap().id, "factory");
}

#[test]
fn invalid_and_duplicate_ids_leave_the_store_unchanged() {
    let store = SqliteStore::in_memory().unwrap();
    for id in ["", "-a", "a/b", &"a".repeat(65)] {
        assert_eq!(store.create_workspace(id).unwrap_err().code, "invalid-id");
    }
    store.create_workspace("valid").unwrap();
    assert_eq!(store.workspaces().unwrap().len(), 1);
    assert_eq!(
        store.workspace("missing").unwrap_err().code,
        "unknown-workspace"
    );
}

#[test]
fn adding_the_same_facts_again_is_a_no_op_and_other_facts_are_refused() {
    let store = SqliteStore::in_memory().unwrap();
    assert!(store.create_workspace("one").unwrap().added);
    assert!(!store.create_workspace("one").unwrap().added);
    assert_eq!(store.workspaces().unwrap().len(), 1);

    let mut api = project("one", "api");
    api.remote_url = Some("git@example.test:Api.git".into());
    assert!(store.add_project(&api).unwrap().added);
    let again = store.add_project(&api).unwrap();
    assert!(!again.added);
    assert_eq!(again.item, api);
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
    assert_eq!(store.projects("one").unwrap(), [api]);
}

#[test]
fn removal_takes_the_projects_and_is_refused_while_a_record_belongs_to_the_workspace() {
    let store = SqliteStore::in_memory().unwrap();
    store.create_workspace("empty").unwrap();
    store.add_project(&project("empty", "api")).unwrap();
    store.remove_workspace("empty").unwrap();
    assert!(store.workspaces().unwrap().is_empty());
    store.create_workspace("empty").unwrap();
    assert!(store.projects("empty").unwrap().is_empty());

    store.create_workspace("busy").unwrap();
    store.add_project(&project("busy", "api")).unwrap();
    store
        .in_record_workspace("busy")
        .unwrap()
        .open_record(&NewRecord {
            body: "Kept".into(),
            project_slugs: vec!["busy/api".into()],
            generated_by_ids: vec![],
        })
        .unwrap();
    assert_eq!(
        store.remove_workspace("busy").unwrap_err().code,
        "workspace-in-use"
    );
    assert_eq!(store.projects("busy").unwrap().len(), 1);
    assert_eq!(
        store.remove_workspace("missing").unwrap_err().code,
        "unknown-workspace"
    );
}
