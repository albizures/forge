use forge_records_store::SqliteStore;
use rusqlite::{Connection, OpenFlags};

#[test]
fn fresh_schema_keeps_notes_on_records_and_none_of_the_old_check_tables() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    let store = SqliteStore::open(&path).unwrap();
    drop(store);
    let connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let exists = |name: &str| -> bool {
        connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = ?1)",
                [name],
                |row| row.get(0),
            )
            .unwrap()
    };
    for table in ["checks", "findings", "finding_activities"] {
        assert!(exists(table), "missing table {table}");
    }
    for table in [
        "record_checks",
        "record_findings",
        "check_assessments",
        "check_invalidations",
        "check_activities",
        "record_attempts",
        "record_work",
        "record_work_invalidations",
        "assignment_check_attempts",
        "dispatch_holds",
        "project_check_templates",
        "project_check_template_changes",
        "task_checks",
        "task_findings",
        // One Profile has one board.
        "workspaces",
        // Worktrees, Worktree Claims and Setup Hooks are not records' business.
        "project_managed_worktree_configuration",
        "worktree_claims",
    ] {
        assert!(!exists(table), "obsolete table {table}");
    }
    let worktree_tables: Vec<String> = connection
        .prepare(
            "SELECT name FROM sqlite_schema
             WHERE name LIKE '%worktree%' OR name LIKE '%claim%' OR name LIKE '%hook%'",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(worktree_tables, Vec::<String>::new());
    for table in ["checks", "findings"] {
        let owner_fk: String = connection
            .query_row(
                "SELECT \"table\" FROM pragma_foreign_key_list(?1) WHERE \"from\" = 'record_id'",
                [table],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(owner_fk, "records");
    }
    assert!(
        !columns(&connection, "records")
            .iter()
            .any(|name| name == "task_kind")
    );
    // Only the schema-20 upgrade ever wrote these.
    for (table, column) in [
        ("record_updates", "from_mode"),
        ("record_updates", "to_mode"),
        ("record_updates", "mode_actor"),
        ("record_updates", "mode_message"),
        ("record_updates", "assessment_id"),
        ("record_updates", "finding_activity_id"),
        ("checks", "labels"),
        ("checks", "invalidated"),
        ("checks", "migrated"),
        ("findings", "labels"),
        ("findings", "migrated"),
        ("finding_activities", "labels"),
    ] {
        assert!(
            !columns(&connection, table)
                .iter()
                .any(|name| name == column),
            "history column {table}.{column}"
        );
    }
}

fn columns(connection: &Connection, table: &str) -> Vec<String> {
    connection
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
        .unwrap()
        .query_map([table], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

// Changed: the CHECK that kept a Checkout on Tasks only is dropped, since the Record's Scheme
// Version decides which types hold one, and Rust enforces it. The database still keeps a Checkout
// whole.
#[test]
fn the_database_keeps_a_checkout_whole() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    drop(SqliteStore::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
             VALUES (1, 'task', 'default', 1, 'Task', 'open');",
        )
        .unwrap();
    let set = |machine: Option<&str>, path: Option<&str>| {
        connection.execute(
            "UPDATE records SET checkout_machine = ?1, checkout_path = ?2 WHERE id = 1",
            rusqlite::params![machine, path],
        )
    };
    assert!(set(Some("m"), None).is_err());
    assert!(set(None, Some("/p")).is_err());
    assert!(set(Some(" "), Some("/p")).is_err());
    assert_eq!(set(Some("m"), Some("/p")).unwrap(), 1);
    assert_eq!(set(None, None).unwrap(), 1);

    let entry = |kind: &str, from: [Option<&str>; 2], to: [Option<&str>; 2]| {
        connection.execute(
            "INSERT INTO record_updates (record_id, created_at_millis, kind, from_machine, from_path, to_machine, to_path)
             VALUES (1, 0, ?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![kind, from[0], from[1], to[0], to[1]],
        )
    };
    assert!(entry("checkout", [None, None], [Some("m"), None]).is_err());
    assert!(entry("checkout", [Some("m"), None], [None, None]).is_err());
    assert!(entry("body-edited", [None, None], [Some("m"), Some("/p")]).is_err());
    assert!(entry("checkout", [None, None], [Some("m"), Some("/p")]).is_ok());
    assert!(entry("checkout", [Some("m"), Some("/p")], [None, None]).is_ok());
}

/// The Project Id is history, so it needs no registered Project.
#[test]
fn only_a_project_scope_entry_names_a_project_and_it_always_does() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    drop(SqliteStore::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "INSERT INTO records (id, record_type, scheme_name, scheme_version, body, status)
             VALUES (1, 'wayfinder', 'default', 1, 'Map', 'open');",
        )
        .unwrap();
    let entry = |kind: &str, project: Option<&str>| {
        connection.execute(
            "INSERT INTO record_updates (record_id, created_at_millis, kind, project_id)
             VALUES (1, 0, ?1, ?2)",
            rusqlite::params![kind, project],
        )
    };
    for kind in ["project-added", "project-removed"] {
        assert_eq!(entry(kind, Some("gone")).unwrap(), 1);
        assert!(entry(kind, None).is_err(), "{kind}");
    }
    for kind in [
        "created",
        "body-edited",
        "status-transition",
        "relationship-added",
        "relationship-removed",
        "comment-added",
        "comment-deleted",
        "reopened",
        "check-added",
        "check-deleted",
        "finding-raised",
        "finding-resolved",
        "finding-reopened",
        "checkout",
    ] {
        assert_eq!(entry(kind, None).unwrap(), 1);
        assert!(entry(kind, Some("gone")).is_err(), "{kind}");
    }
}
