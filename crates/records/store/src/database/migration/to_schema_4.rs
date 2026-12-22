//! Schema 3 to 4: the Update Log can hold a Project added to a Record's scope, or removed from it.
use super::Step;
#[cfg(test)]
use crate::database::open::Schema;

pub(in crate::database) const TO_SCHEMA_4: Step = Step {
    // Every entry of schema 3 is valid in schema 4.
    check: |_| Ok(()),
    sql: include_str!("to-schema-4.sql"),
    then: |_| Ok(()),
};

/// Schema 3 as the release before changeable Project Scopes made it, kept as it was.
#[cfg(test)]
pub(in crate::database) const SCHEMA_3: Schema = Schema {
    tables: &[
        include_str!("schema-3/projects.sql"),
        include_str!("schema-3/schemes.sql"),
        include_str!("schema-3/records.sql"),
        include_str!("schema-3/notes.sql"),
        include_str!("schema-3/forced_completions.sql"),
    ],
    migrations: &[super::TO_SCHEMA_2, super::TO_SCHEMA_3],
    seed: super::insert_default_1,
};

#[cfg(test)]
mod tests {
    use super::SCHEMA_3;
    use crate::database::{
        BACKUPS,
        open::{CURRENT, open_as},
    };
    use rusqlite::{Connection, types::Value};
    use std::{collections::BTreeMap, fs, path::Path, time::Duration};

    const BUSY: Duration = Duration::from_millis(100);

    /// A board of schema 3 with some of everything, beside its `default@1`.
    const BOARD: &str = include_str!("schema-3/board.sql");

    /// The columns of every table of schema 3, with the numbering of deleted notes.
    fn columns(connection: &Connection) -> BTreeMap<String, Vec<String>> {
        let mut columns: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut statement = connection
            .prepare(
                "SELECT t.name, c.name FROM sqlite_schema t, pragma_table_info(t.name) c
                 WHERE t.type = 'table' ORDER BY t.name, c.cid",
            )
            .unwrap();
        let mut rows = statement.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            let table = columns.entry(row.get(0).unwrap()).or_default();
            table.push(row.get(1).unwrap());
        }
        columns
    }

    /// Every row of those tables, in those columns.
    fn rows(
        connection: &Connection,
        columns: &BTreeMap<String, Vec<String>>,
    ) -> BTreeMap<String, Vec<Vec<Value>>> {
        columns
            .iter()
            .map(|(table, names)| {
                let mut statement = connection
                    .prepare(&format!(
                        "SELECT {} FROM {table} ORDER BY 1, 2",
                        names.join(", ")
                    ))
                    .unwrap();
                let rows = statement
                    .query_map([], |row| {
                        (0..names.len()).map(|column| row.get(column)).collect()
                    })
                    .unwrap()
                    .collect::<Result<_, _>>()
                    .unwrap();
                (table.clone(), rows)
            })
            .collect()
    }

    fn board_of_schema_3(path: &Path) -> Connection {
        let old = open_as(path, BUSY, &SCHEMA_3).unwrap();
        old.execute_batch(BOARD).unwrap();
        // From before ADR-0004, when entries did not name their Kind.
        old.execute_batch(
            "INSERT INTO record_updates (record_id, created_at_millis, kind, related_record_id)
             VALUES (8, 1700000099000, 'relationship-added', 7);",
        )
        .unwrap();
        old
    }

    #[test]
    fn every_row_of_schema_3_is_kept_after_a_backup() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("records.sqlite3");
        let old = board_of_schema_3(&path);
        let columns = columns(&old);
        let before = rows(&old, &columns);
        for (table, rows) in &before {
            assert!(!rows.is_empty(), "the board has nothing in {table}");
        }
        drop(old);

        let connection = open_as(&path, BUSY, &CURRENT).unwrap();

        assert_eq!(rows(&connection, &columns), before);
        let backups: Vec<_> = fs::read_dir(directory.path().join(BACKUPS))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        let [backup] = &backups[..] else {
            panic!("{backups:?}");
        };
        let backup = Connection::open(backup).unwrap();
        assert_eq!(rows(&backup, &columns), before);
    }

    #[test]
    fn a_migrated_board_still_refuses_updates_to_scope_rows() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("records.sqlite3");
        drop(board_of_schema_3(&path));
        let connection = open_as(&path, BUSY, &CURRENT).unwrap();

        let refused = connection
            .execute("UPDATE record_projects SET project_id = 'unused'", [])
            .unwrap_err();

        assert!(
            refused.to_string().contains("scope is immutable"),
            "{refused}"
        );
    }
}
