use forge_records_store::SqliteProjectRepository;
use rusqlite::{Connection, OpenFlags};

#[test]
fn fresh_schema_keeps_notes_on_records_and_none_of_the_old_check_tables() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.sqlite3");
    let store = SqliteProjectRepository::open(&path).unwrap();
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
