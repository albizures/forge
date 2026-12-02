//! The 20 to 21 step, driven through the store's offline upgrade entry point on a
//! synthetic schema 20 store built from the frozen contract.
use forge_app::{RecordRelationshipKind, RecordRepository, RecordStatus, RecordUpdateKind};
use forge_store::{SqliteProjectRepository, upgrade};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const SCHEMA_20: &str = include_str!("../src/upgrade/schema20.sql");
const SYNTHETIC: &str = include_str!("fixtures/schema20_synthetic.sql");

/// Tables the 20 to 21 step drops so far.
const DROPPED: [&str; 19] = [
    "agent_dispatch_configuration",
    "assignment_authorization_audits",
    "assignment_context_bootstrap",
    "assignment_execution_bindings",
    "assignment_nudges",
    "assignment_prompt_intents",
    "assignment_sessions",
    "builds_on_dependencies",
    "dispatch_provider_generation",
    "ordering_only_dependencies",
    "project_agent_dispatch_configuration",
    "retained_work_recoveries",
    "task_base_commits",
    "task_progress",
    "task_progress_resets",
    "task_retry_counts",
    "task_stacks",
    "task_unchanged_results",
    "workspace_profile_preflight_blockers",
];

/// Tables the step reshapes; the comparison script checks what they keep.
const RESHAPED: [&str; 3] = ["record_relationships", "record_updates", "records"];

fn columns(path: &Path, table: &str) -> Vec<String> {
    Connection::open(path)
        .unwrap()
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

struct Fixture {
    root: PathBuf,
    source: PathBuf,
}

impl Fixture {
    /// A synthetic schema 20 store, with `extra` SQL applied after the fixture rows.
    fn new(extra: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "forge-upgrade-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("source.db");
        let c = Connection::open(&source).unwrap();
        c.execute_batch(SCHEMA_20).unwrap();
        c.execute_batch(SYNTHETIC).unwrap();
        c.execute_batch(extra).unwrap();
        drop(c);
        Self { root, source }
    }

    fn copy(&self, name: &str) -> PathBuf {
        let copy = self.root.join(name);
        upgrade::snapshot(&self.source, &copy).unwrap();
        copy
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn tables(path: &Path) -> Vec<String> {
    Connection::open(path)
        .unwrap()
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn compare(old: &Path, new: &Path) -> std::process::Output {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/compare_schema_20_to_21.py");
    Command::new("python3")
        .arg("-I")
        .arg(script)
        .arg(old)
        .arg(new)
        .output()
        .expect("python3 runs the comparison script")
}

#[test]
fn a_synthetic_schema_20_store_upgrades_to_21_and_keeps_everything_else() {
    let f = Fixture::new("");
    let source_bytes = fs::read(&f.source).unwrap();
    let before = upgrade::inspect(&f.source).unwrap();
    assert_eq!(before.schema, Some(20));
    assert_eq!(before.blockers, Vec::<String>::new());

    let copy = f.copy("copy.db");
    let after = upgrade::migrate(&copy).unwrap();

    assert_eq!(after.schema, Some(21));
    assert_eq!(fs::read(&f.source).unwrap(), source_bytes);
    let remaining = tables(&copy);
    for dropped in DROPPED {
        assert!(!remaining.contains(&dropped.to_string()), "{dropped} kept");
    }
    for table in after
        .tables
        .iter()
        .filter(|t| !RESHAPED.contains(&t.name.as_str()))
    {
        assert!(
            before.tables.contains(table),
            "{} changed in the step",
            table.name
        );
    }
    assert_eq!(after.tables.len(), before.tables.len() - DROPPED.len());
    assert!(!columns(&copy, "records").contains(&"execution_mode".to_string()));
    assert!(
        columns(&copy, "record_updates")
            .ends_with(&["message".to_string(), "previous_resolution".to_string()])
    );

    let store = SqliteProjectRepository::open(&copy)
        .unwrap()
        .in_record_workspace("main")
        .unwrap();
    let task = store.show_record(2).unwrap();
    assert_eq!(task.status, RecordStatus::InProgress);
    assert_eq!(task.body, "Task with work");
    let forced = store.forced_completion(3).unwrap().unwrap();
    assert_eq!(
        (forced.update_id, forced.resolution.as_str()),
        (11, "Shipped by hand")
    );
    // The Update Log keeps its old wording, and takes the new reopen kind.
    let updates = store.list_record_updates(2).unwrap();
    assert!(updates.iter().any(|u| u.id.0 == 4
        && u.kind
            == RecordUpdateKind::ExecutionModeChanged {
                from: "manual".into(),
                to: "dispatched".into(),
                actor: "operator".into(),
                message: "Dispatch it".into(),
            }));
    // Builds-On (6 on 2), legacy (4 on 2) and ordering-only (5 on 3) links are all
    // Waits-For now, and old Updates keep saying depends-on.
    for (waiting, prerequisite) in [(4, 2), (5, 3), (6, 2)] {
        let record = store.show_record(waiting).unwrap();
        assert_eq!(
            record
                .relationships
                .iter()
                .map(|r| (r.kind, r.from_id, r.to_id))
                .collect::<Vec<_>>(),
            [(RecordRelationshipKind::WaitsFor, waiting, prerequisite)]
        );
    }
    assert!(
        store
            .list_record_updates(4)
            .unwrap()
            .iter()
            .any(|u| u.id.0 == 3
                && u.kind
                    == RecordUpdateKind::RelationshipAdded {
                        related_record_id: 2,
                        relationship_kind: Some(RecordRelationshipKind::DependsOn),
                    })
    );
    assert_eq!(store.readiness(4).unwrap().blocked_by, [2]);
    assert!(store.readiness(5).unwrap().may_start());
    drop(store);

    let compared = compare(&f.source, &copy);
    assert!(
        compared.status.success(),
        "{}{}",
        String::from_utf8_lossy(&compared.stdout),
        String::from_utf8_lossy(&compared.stderr)
    );

    let store = SqliteProjectRepository::open(&copy)
        .unwrap()
        .in_record_workspace("main")
        .unwrap();
    let reopened = store.reopen_record(3, "Not shipped after all").unwrap();
    assert_eq!(reopened.status, RecordStatus::Open);
    let RecordUpdateKind::Reopened {
        previous_resolution,
        ..
    } = &store.list_record_updates(3).unwrap()[0].kind
    else {
        panic!("not a reopen");
    };
    assert_eq!(previous_resolution.as_deref(), Some("Shipped by hand"));
}

#[test]
fn the_comparison_script_names_a_kept_row_the_step_changed() {
    let f = Fixture::new("");
    let copy = f.copy("copy.db");
    upgrade::migrate(&copy).unwrap();
    Connection::open(&copy)
        .unwrap()
        .execute(
            "UPDATE record_comments SET body = 'Rewritten' WHERE id = 5",
            [],
        )
        .unwrap();

    let compared = compare(&f.source, &copy);

    assert_eq!(compared.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&compared.stdout),
        "record_comments rows differ: 1 lost, 1 added\n"
    );
}

#[test]
fn each_refusal_names_its_cause_and_leaves_the_source_byte_identical() {
    let cases = [
        (
            "UPDATE agent_assignments SET closed_at_millis = NULL, closure_reason = NULL WHERE id = 'asg-2'",
            "open Assignment asg-2 on Record 2",
        ),
        (
            "UPDATE agent_assignment_resources SET retired_at_millis = NULL WHERE resource_kind = 'pane'",
            "unretired Assignment resource pane pane-7 of Assignment asg-1",
        ),
        (
            "UPDATE agent_dispatch_configuration SET scan_lease_until_millis = 9000000000000",
            "live dispatch scan lease held by old-daemon until 9000000000000",
        ),
    ];
    for (sql, cause) in cases {
        let f = Fixture::new(sql);
        let bytes = fs::read(&f.source).unwrap();

        assert_eq!(upgrade::inspect(&f.source).unwrap().blockers, vec![cause]);
        let refused = upgrade::snapshot(&f.source, &f.root.join("refused.db")).unwrap_err();
        assert_eq!(refused.message, cause);
        let refused = upgrade::migrate(&f.source).unwrap_err();
        assert_eq!(refused.message, cause);

        assert_eq!(fs::read(&f.source).unwrap(), bytes, "{cause}");
    }
}

#[test]
fn claims_in_any_state_open_attempts_holds_and_unfinished_tasks_do_not_refuse() {
    let f = Fixture::new(
        "UPDATE worktree_claims SET state = 'cleanup-required' WHERE record_id = 2;
         INSERT INTO dispatch_holds VALUES (2, 'Held as well');",
    );
    let open_attempts: i64 = Connection::open(&f.source)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM record_attempts WHERE closed = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open_attempts, 1);

    assert_eq!(
        upgrade::inspect(&f.source).unwrap().blockers,
        Vec::<String>::new()
    );
    let copy = f.copy("copy.db");
    assert_eq!(upgrade::migrate(&copy).unwrap().schema, Some(21));
}

#[test]
fn a_schema_19_or_older_source_is_sent_to_the_stop_revision() {
    for version in [7, 13, 19] {
        let f = Fixture::new(&format!("PRAGMA user_version = {version}"));
        let bytes = fs::read(&f.source).unwrap();

        let refused = upgrade::inspect(&f.source).unwrap_err();
        assert!(
            refused
                .message
                .contains(&format!("schema {version} is older than schema 20"))
        );
        assert!(
            refused.message.contains("Stop revision (56cd147)"),
            "{}",
            refused.message
        );
        assert!(upgrade::snapshot(&f.source, &f.root.join("refused.db")).is_err());
        assert!(upgrade::migrate(&f.source).is_err());

        assert_eq!(fs::read(&f.source).unwrap(), bytes);
    }
}

#[test]
fn newer_foreign_and_falsely_stamped_stores_are_refused_read_only() {
    for extra in [
        "PRAGMA user_version = 22",
        "PRAGMA application_id = 0",
        "PRAGMA user_version = 21",
        "CREATE TABLE surprising (id INTEGER)",
    ] {
        let f = Fixture::new(extra);
        let bytes = fs::read(&f.source).unwrap();
        assert!(upgrade::inspect(&f.source).is_err(), "{extra}");
        assert!(upgrade::migrate(&f.source).is_err(), "{extra}");
        assert_eq!(fs::read(&f.source).unwrap(), bytes);
    }
}

#[test]
fn a_schema_21_store_transfers_as_it_is() {
    let f = Fixture::new("");
    let first = f.copy("first.db");
    let upgraded = upgrade::migrate(&first).unwrap();

    let second = f.root.join("second.db");
    assert_eq!(upgrade::snapshot(&first, &second).unwrap(), upgraded);
    assert_eq!(upgrade::migrate(&second).unwrap(), upgraded);
}

#[test]
fn a_record_this_version_cannot_decode_refuses_the_step_naming_it() {
    let f = Fixture::new(
        "INSERT INTO records VALUES (13, 'generic', 'main', 'Odd link', 'open', NULL, 'manual');
         INSERT INTO record_relationships VALUES (13, 7, NULL, NULL, 'parent-child');",
    );
    let copy = f.copy("copy.db");
    let bytes = fs::read(&copy).unwrap();

    let refused = upgrade::migrate(&copy).unwrap_err();

    assert!(
        refused
            .message
            .starts_with("Record 7 cannot be read by this version"),
        "{}",
        refused.message
    );
    assert_eq!(fs::read(&copy).unwrap(), bytes);
}

#[test]
fn the_target_takes_no_decisions() {
    let capabilities = upgrade::capabilities();
    assert_eq!(capabilities.target_schema, 21);
    assert_eq!(capabilities.supported_sources, vec![20, 21]);
    assert!(!capabilities.waits_for_decisions);

    let f = Fixture::new("");
    let copy = f.copy("copy.db");
    let bytes = fs::read(&copy).unwrap();
    let decision = forge_app::storage_upgrade::WaitsForDecision {
        from_id: 4,
        to_id: 2,
    };
    assert!(upgrade::migrate_with_decisions(&copy, &[decision]).is_err());
    assert_eq!(fs::read(&copy).unwrap(), bytes);
}

#[test]
fn snapshot_includes_committed_wal_rows() {
    let f = Fixture::new("");
    let c = Connection::open(&f.source).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.execute_batch("INSERT INTO record_comments VALUES (6, 2, 1003, 'operator', 'WAL history')")
        .unwrap();
    let before = upgrade::inspect(&f.source).unwrap();
    let copy = f.root.join("wal-copy.db");
    assert_eq!(upgrade::snapshot(&f.source, &copy).unwrap(), before);
    upgrade::migrate(&copy).unwrap();
    let comments: i64 = Connection::open(&copy)
        .unwrap()
        .query_row("SELECT count(*) FROM record_comments", [], |r| r.get(0))
        .unwrap();
    assert_eq!(comments, 4);
    drop(c);
}

#[test]
fn only_an_empty_or_fresh_destination_is_pristine() {
    let f = Fixture::new("");
    let empty = f.root.join("empty.db");
    fs::write(&empty, []).unwrap();
    assert!(upgrade::inspect(&empty).unwrap().pristine);
    drop(SqliteProjectRepository::open(&empty).unwrap());
    let fresh = upgrade::inspect(&empty).unwrap();
    assert_eq!(fresh.schema, Some(21));
    assert!(fresh.pristine);
    assert!(!upgrade::inspect(&f.source).unwrap().pristine);
}

#[test]
fn an_undecodable_finding_check_or_update_refuses_the_step_naming_it() {
    let cases = [
        (
            "UPDATE finding_activities SET amendment = 'not json' WHERE id = 11",
            "Record 2 Finding 5 cannot be read by this version",
        ),
        (
            "UPDATE check_assessments SET evidence_json = 'not json' WHERE id = 1",
            "Record 2 Check 1 cannot be read by this version",
        ),
        (
            "UPDATE forced_completions SET bypassed_gates_json = '[\"Implementation\"]'",
            "Record 3 cannot be read by this version",
        ),
        (
            "UPDATE record_updates SET from_status = 'sideways' WHERE id = 5",
            "Record 2 Update 5 cannot be read by this version",
        ),
    ];
    for (sql, named) in cases {
        let f = Fixture::new(sql);
        let copy = f.copy("copy.db");
        let bytes = fs::read(&copy).unwrap();

        let refused = upgrade::migrate(&copy).unwrap_err();

        assert!(refused.message.starts_with(named), "{}", refused.message);
        assert_eq!(fs::read(&copy).unwrap(), bytes);
    }
}
