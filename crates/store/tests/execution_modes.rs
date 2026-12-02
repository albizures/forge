use forge_app::{
    AgentAssignmentClosureReason, AgentDispatchRepository, ExecutionMode, NewAgentAssignment,
    NewTypedRecord, Project, ProjectRepository, RecordRepository, RecordStatus, RecordType,
    WorkspaceRepository,
};
use forge_store::SqliteProjectRepository;

struct Fixture {
    root: std::path::PathBuf,
    store: SqliteProjectRepository,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "forge-modes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("workspace")).unwrap();
        let store = SqliteProjectRepository::open(&root.join("store.sqlite")).unwrap();
        store.insert_legacy_agent_profiles().unwrap();
        store
            .create_workspace("test", "Test", &root.join("workspace"))
            .unwrap();
        store
            .register(&Project {
                reference: "test/api".into(),
                workspace_id: "test".into(),
                slug: "api".into(),
                project_root: root.join("workspace"),
                origin_url: "https://example.test/api.git".into(),
            })
            .unwrap();
        std::fs::create_dir_all(root.join("other")).unwrap();
        store
            .create_workspace("other", "Other", &root.join("other"))
            .unwrap();
        Self { root, store }
    }
    fn open(&self, kind: RecordType, scoped: bool) -> forge_app::Record {
        self.store
            .in_record_workspace("test")
            .unwrap()
            .open_typed_record(&NewTypedRecord {
                record_type: kind,
                body: "Deliver work".into(),
                project_slugs: if scoped {
                    vec!["test/api".into()]
                } else {
                    vec![]
                },
                generated_by_ids: vec![],
            })
            .unwrap()
    }
    /// A Project Task stated to be Dispatched, whatever mode a new Task gets.
    fn dispatched(&self) -> forge_app::Record {
        let task = self.open(RecordType::Task, true);
        self.store
            .set_stored_execution_mode(task.id, ExecutionMode::Dispatched)
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn change(
    store: &dyn RecordRepository,
    id: u64,
    expected: ExecutionMode,
    mode: ExecutionMode,
) -> Result<forge_app::Record, forge_app::RegistrationError> {
    store.set_record_execution_mode(id, expected, mode, "operator", "Explicit policy handoff")
}

#[test]
fn fixture_mode_is_stored_from_any_mode_without_a_pinned_profile_or_history() {
    use ExecutionMode::{Dispatched, Manual};
    let f = Fixture::new();
    let task = f.open(RecordType::Task, true);
    let before = f.store.list_record_updates(task.id).unwrap();
    for mode in [Manual, Dispatched, Dispatched, Manual] {
        let set = f.store.set_stored_execution_mode(task.id, mode).unwrap();
        assert_eq!(set.execution_mode, mode);
        let reopened = SqliteProjectRepository::open(&f.root.join("store.sqlite")).unwrap();
        assert_eq!(reopened.show_record(task.id).unwrap().execution_mode, mode);
    }
    assert_eq!(f.store.list_record_updates(task.id).unwrap(), before);
    assert_eq!(
        f.store
            .set_stored_execution_mode(task.id + 1, Manual)
            .unwrap_err()
            .code,
        "record-not-found"
    );
}

#[test]
fn creation_defaults_and_operator_start_are_independent_of_lifecycle_and_profiles() {
    use ExecutionMode::{Dispatched, Manual};
    let f = Fixture::new();
    let s = f.store.in_record_workspace("test").unwrap();
    let generic = s
        .open_record(&forge_app::NewRecord {
            body: "Generic".into(),
            project_slugs: vec![],
            generated_by_ids: vec![],
        })
        .unwrap();
    assert_eq!(generic.execution_mode, Manual);
    s.start_record(generic.id).unwrap();
    s.done_record(generic.id, None).unwrap();
    assert_eq!(
        change(&s, generic.id, Manual, Dispatched).unwrap_err().code,
        "invalid-transition"
    );
    for kind in [
        RecordType::Task,
        RecordType::Wayfinder,
        RecordType::Initiative,
    ] {
        let record = f.open(kind, false);
        assert_eq!(record.execution_mode, Manual);
        assert_eq!(s.start_record(record.id).unwrap().execution_mode, Manual);
    }
    for kind in [
        RecordType::Spec,
        RecordType::Wayfinder,
        RecordType::Initiative,
    ] {
        assert_eq!(f.open(kind, true).execution_mode, Manual);
    }
    let task = f.open(RecordType::Task, true);
    assert_eq!(task.execution_mode, Manual);
    let started = s.start_record(task.id).unwrap();
    assert_eq!(started.execution_mode, Manual);
    assert_eq!(started.status, RecordStatus::InProgress);
    assert_eq!(
        change(&s, task.id, Manual, Dispatched).unwrap_err().code,
        "invalid-check-profile"
    );
    assert_eq!(
        s.show_record(task.id).unwrap().status,
        RecordStatus::InProgress
    );
    assert_eq!(s.show_record(task.id).unwrap().execution_mode, Manual);
    let spec = f.open(RecordType::Spec, true);
    assert_eq!(
        s.open_task_under_spec("Child", spec.id, vec![])
            .unwrap()
            .execution_mode,
        Manual
    );
    for scoped in [false, true] {
        let wayfinder = f.open(RecordType::Wayfinder, scoped);
        assert_eq!(
            s.open_task_under_wayfinder("Child", wayfinder.id, None, vec![])
                .unwrap()
                .execution_mode,
            Manual
        );
        assert_eq!(
            s.open_grilling_under_wayfinder("Decide", wayfinder.id, None, vec![])
                .unwrap()
                .execution_mode,
            Manual
        );
    }
    assert_eq!(
        change(
            &f.store.in_record_workspace("other").unwrap(),
            task.id,
            Manual,
            Dispatched
        )
        .unwrap_err()
        .code,
        "cross-workspace-record"
    );
    let non_task = f.open(RecordType::Wayfinder, false);
    assert_eq!(
        change(&s, non_task.id, Manual, Dispatched)
            .unwrap()
            .execution_mode,
        Dispatched
    );
}

#[test]
fn operator_start_of_a_dispatched_task_is_refused_without_changes_until_manual_is_selected() {
    use ExecutionMode::{Dispatched, Manual};
    let f = Fixture::new();
    let s = f.store.in_record_workspace("test").unwrap();
    let task = f.dispatched();
    let before = s.list_record_updates(task.id).unwrap();
    assert_eq!(
        s.start_record(task.id).unwrap_err().code,
        "dispatched-start-forbidden"
    );
    assert_eq!(s.list_record_updates(task.id).unwrap(), before);
    assert_eq!(s.show_record(task.id).unwrap(), task);
    change(&s, task.id, Dispatched, Manual).unwrap();
    assert_eq!(s.start_record(task.id).unwrap().execution_mode, Manual);
}

#[test]
fn dispatched_task_cannot_complete_through_operator_done() {
    let f = Fixture::new();
    let task = f.dispatched();
    f.store
        .create_agent_assignment(&NewAgentAssignment {
            id: "historical".into(),
            record_id: task.id,
            project_slug: "test/api".into(),
            profile_revision: 1,
        })
        .unwrap();
    f.store.start_owned_record(task.id, "historical").unwrap();
    let before = f.store.list_record_updates(task.id).unwrap();
    assert_eq!(
        f.store.done_record(task.id, None).unwrap_err().code,
        "dispatched-completion-forbidden"
    );
    assert_eq!(f.store.list_record_updates(task.id).unwrap(), before);
}

#[test]
fn confirmed_retirement_without_resources_allows_explicit_manual_policy() {
    let f = Fixture::new();
    let task = f.dispatched();
    f.store
        .create_agent_assignment(&NewAgentAssignment {
            id: "retired".into(),
            record_id: task.id,
            project_slug: "test/api".into(),
            profile_revision: 1,
        })
        .unwrap();
    f.store
        .close_agent_assignment("retired", AgentAssignmentClosureReason::Retired)
        .unwrap();
    change(
        &f.store,
        task.id,
        ExecutionMode::Dispatched,
        ExecutionMode::Manual,
    )
    .unwrap();
    assert_eq!(
        f.store.start_record(task.id).unwrap().execution_mode,
        ExecutionMode::Manual
    );
}

#[test]
fn refused_start_and_completion_of_a_dispatched_task_name_the_mode_command() {
    let f = Fixture::new();
    let task = f.dispatched();
    let start = f.store.start_record(task.id).unwrap_err();
    assert_eq!(start.code, "dispatched-start-forbidden");
    assert!(start.message.contains("forge record execution-mode"));
    f.store
        .create_agent_assignment(&NewAgentAssignment {
            id: "historical".into(),
            record_id: task.id,
            project_slug: "test/api".into(),
            profile_revision: 1,
        })
        .unwrap();
    f.store.start_owned_record(task.id, "historical").unwrap();
    let done = f.store.done_record(task.id, None).unwrap_err();
    assert_eq!(done.code, "dispatched-completion-forbidden");
    assert!(done.message.contains("forge record execution-mode"));
}
