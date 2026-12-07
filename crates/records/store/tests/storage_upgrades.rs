//! The 20 to 21 step, driven through the store's offline upgrade entry point on a
//! synthetic schema 20 store built from the frozen contract.
use forge_records_app::{RecordRelationshipKind, RecordRepository, RecordStatus, RecordUpdateKind};
use forge_records_store::{SqliteProjectRepository, upgrade};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const SCHEMA_20: &str = include_str!("../src/upgrade/schema20.sql");
const SYNTHETIC: &str = include_str!("fixtures/schema20_synthetic.sql");

/// Tables the 20 to 21 step drops.
const DROPPED: [&str; 32] = [
    "agent_assignment_resources",
    "agent_assignments",
    "agent_dispatch_configuration",
    "agent_profiles",
    "assignment_authorization_audits",
    "assignment_check_attempts",
    "assignment_context_bootstrap",
    "assignment_execution_bindings",
    "assignment_nudges",
    "assignment_prompt_intents",
    "assignment_sessions",
    "assignment_unknown_resource_resolutions",
    "builds_on_dependencies",
    "check_activities",
    "dispatch_holds",
    "dispatch_provider_generation",
    "ordering_only_dependencies",
    "project_agent_dispatch_configuration",
    "project_check_template_changes",
    "project_check_templates",
    "record_attempts",
    "record_work",
    "record_work_invalidations",
    "retained_work_recoveries",
    "task_base_commits",
    "task_progress",
    "task_progress_resets",
    "task_retry_counts",
    "task_stacks",
    "task_unchanged_results",
    "workspace_dispatch_configuration",
    "workspace_profile_preflight_blockers",
];

/// Tables the step reshapes; the comparison script checks what they keep.
const RESHAPED: [&str; 3] = ["record_relationships", "record_updates", "records"];

/// Tables the step converts into notes, and the note tables it creates.
const CONVERTED: [&str; 5] = [
    "check_assessments",
    "check_invalidations",
    "finding_activities",
    "record_checks",
    "record_findings",
];
const NOTES: [&str; 3] = ["checks", "findings", "finding_activities"];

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
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/compare_schema_20_to_21.py");
    Command::new("python3")
        .arg("-I")
        .arg(script)
        .arg(old)
        .arg(new)
        .output()
        .expect("python3 runs the comparison script")
}

#[test]
#[allow(clippy::too_many_lines)] // One fixture, every rule of the step.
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
    for converted in CONVERTED.iter().filter(|t| !NOTES.contains(t)) {
        assert!(
            !remaining.contains(&converted.to_string()),
            "{converted} kept"
        );
    }
    for table in after
        .tables
        .iter()
        .filter(|t| !RESHAPED.contains(&t.name.as_str()) && !NOTES.contains(&t.name.as_str()))
    {
        assert!(
            before.tables.contains(table),
            "{} changed in the step",
            table.name
        );
    }
    assert_eq!(
        after.tables.len(),
        before.tables.len() - DROPPED.len() - CONVERTED.len() + NOTES.len()
    );
    assert!(!columns(&copy, "records").contains(&"execution_mode".to_string()));
    assert!(columns(&copy, "record_updates").ends_with(&[
        "message".to_string(),
        "previous_resolution".to_string(),
        "check_id".to_string(),
        "finding_id".to_string()
    ]));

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
    // Worktree Claims in every state and the Setup Hook come through as they were. No
    // code reads them any more; the tables stay until the schema-1 baseline drops them.
    let kept = Connection::open(&copy).unwrap();
    let claims = kept
        .prepare("SELECT record_id, path, state FROM worktree_claims ORDER BY record_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<(i64, String, String)>, _>>()
        .unwrap();
    assert_eq!(
        claims,
        [
            (
                2,
                "/srv/main/alpha/.forge/worktrees/2".into(),
                "active".into()
            ),
            (
                4,
                "/srv/main/alpha/.forge/worktrees/4".into(),
                "cleanup-required".into()
            ),
            (
                10,
                "/srv/main/alpha/.forge/worktrees/10".into(),
                "reserving".into()
            ),
        ]
    );
    let hook: String = kept
        .query_row(
            "SELECT setup_hook FROM project_managed_worktree_configuration WHERE project_slug = 'alpha'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hook, "scripts/setup.sh");
    drop(kept);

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
#[allow(clippy::too_many_lines)] // One fixture, every rule of the step.
fn past_checks_and_findings_become_notes_under_their_ids() {
    use forge_records_app::findings::FindingState::{Open, Resolved};
    let f = Fixture::new("");
    let copy = f.copy("copy.db");
    upgrade::migrate(&copy).unwrap();
    let store = SqliteProjectRepository::open(&copy)
        .unwrap()
        .in_record_workspace("main")
        .unwrap();
    // Each Assessment is a Check under its ID; the invalidated newest one is marked and
    // the never-assessed Checks are gone.
    let checks = store.list_checks(2).unwrap();
    assert_eq!(
        checks
            .iter()
            .map(|c| (c.id, c.name.as_str(), c.author.as_deref(), c.invalidated))
            .collect::<Vec<_>>(),
        [
            (2, "Implementation", Some("operator"), true),
            (1, "Implementation", Some("agent"), false),
        ]
    );
    assert!(checks.iter().all(|c| c.migrated));
    assert_eq!(
        checks[0]
            .labels
            .iter()
            .map(|l| (l.name.as_str(), l.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("commit", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
            ("invalidated-by", "operator"),
            ("invalidation", "Wrong commit"),
            ("invalidated-at", "140"),
        ]
    );
    assert!(store.list_checks(10).unwrap().is_empty());
    // Every Finding state maps to Open or Resolved, with the old details as labels.
    let findings = store.list_findings(2).unwrap();
    let summary = |f: &forge_records_app::findings::Finding| {
        (
            f.id,
            f.state,
            f.labels
                .iter()
                .map(|l| format!("{}={}", l.name, l.value))
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    assert_eq!(
        findings.iter().map(summary).collect::<Vec<_>>(),
        [
            (
                5,
                Open,
                "severity=major blocking=false state=awaiting-review".into()
            ),
            (
                3,
                Resolved,
                "severity=critical blocking=true state=dismissed".into()
            ),
            (
                2,
                Resolved,
                "severity=minor blocking=false state=resolved".into()
            ),
            (1, Open, "severity=major blocking=true state=open".into()),
        ]
    );
    assert_eq!(
        summary(&store.list_findings(10).unwrap()[0]),
        (4, Open, "severity=minor blocking=false state=open".into())
    );
    let activities = &findings[0].activities;
    assert_eq!(
        activities
            .iter()
            .map(|a| (a.id, a.action, a.author.as_deref(), a.labels.len()))
            .collect::<Vec<_>>(),
        [
            (
                12,
                forge_records_app::findings::FindingAction::Note,
                Some("operator"),
                0
            ),
            (
                11,
                forge_records_app::findings::FindingAction::Note,
                Some("operator"),
                2
            ),
            (
                10,
                forge_records_app::findings::FindingAction::Note,
                Some("agent"),
                4
            ),
            (
                9,
                forge_records_app::findings::FindingAction::Raise,
                Some("operator"),
                0
            ),
        ]
    );
    assert_eq!(
        activities[2]
            .labels
            .iter()
            .map(|l| (l.name.as_str(), l.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("action", "respond"),
            ("response", "fixed"),
            ("commit", "fed789"),
            ("assignment", "asg-2"),
        ]
    );
    assert_eq!(findings[0].message, "To respond");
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
fn the_comparison_script_names_a_converted_note_the_step_got_wrong() {
    for (sql, named) in [
        (
            "UPDATE checks SET author = 'someone' WHERE id = 1",
            "checks row 1 is",
        ),
        (
            "UPDATE findings SET state = 'open' WHERE id = 3",
            "findings row 3 is",
        ),
        (
            "DELETE FROM finding_activities WHERE id = 12",
            "finding_activities IDs differ: missing [12]",
        ),
        (
            "CREATE TABLE record_work (id INTEGER)",
            "record_work should be dropped",
        ),
    ] {
        let f = Fixture::new("");
        let copy = f.copy("copy.db");
        upgrade::migrate(&copy).unwrap();
        Connection::open(&copy).unwrap().execute_batch(sql).unwrap();

        let compared = compare(&f.source, &copy);

        assert_eq!(compared.status.code(), Some(1), "{sql}");
        let stdout = String::from_utf8_lossy(&compared.stdout);
        assert!(stdout.starts_with(named), "{sql}: {stdout}");
    }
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
    let decision = forge_records_app::storage_upgrade::WaitsForDecision {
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
            "DELETE FROM finding_activities WHERE finding_id = 2",
            "Record 2 Finding 2 cannot be read by this version",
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

#[test]
fn an_undecodable_note_in_a_schema_21_source_refuses_the_transfer_naming_it() {
    for (sql, named) in [
        (
            "UPDATE checks SET labels = 'not json' WHERE id = 1",
            "Record 2 Check 1 cannot be read by this version",
        ),
        (
            "UPDATE finding_activities SET labels = '{}' WHERE id = 11",
            "Record 2 Finding 5 cannot be read by this version",
        ),
    ] {
        let f = Fixture::new("");
        let first = f.copy("first.db");
        upgrade::migrate(&first).unwrap();
        Connection::open(&first)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        let bytes = fs::read(&first).unwrap();

        let refused = upgrade::migrate(&first).unwrap_err();

        assert!(refused.message.starts_with(named), "{}", refused.message);
        assert_eq!(fs::read(&first).unwrap(), bytes);
    }
}

#[test]
fn check_ids_are_never_reused_after_the_step() {
    use forge_records_app::checks::{NewCheck, Verdict};
    let f = Fixture::new("");
    let copy = f.copy("copy.db");
    upgrade::migrate(&copy).unwrap();
    let store = SqliteProjectRepository::open(&copy)
        .unwrap()
        .in_record_workspace("main")
        .unwrap();
    let check = NewCheck {
        name: "Review".into(),
        verdict: Verdict::Pass,
        message: "Read it".into(),
        author: None,
    };
    let added = store.add_check(7, &check).unwrap();
    assert_eq!(added.id, 3, "numbered after the highest Assessment");
    store.delete_check(added.id).unwrap();
    drop(store);
    let store = SqliteProjectRepository::open(&copy)
        .unwrap()
        .in_record_workspace("main")
        .unwrap();
    assert_eq!(store.add_check(7, &check).unwrap().id, 4);
    assert_eq!(store.delete_check(1).unwrap_err().code, "migrated-note");
}
