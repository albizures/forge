//! Schema 2 to 3: Record Types come from a Scheme Version, and every Record of an older board is
//! pinned to `default@1`, which keeps what it means.
use super::Step;
#[cfg(test)]
use crate::database::open::Schema;
use rusqlite::Connection;

pub(in crate::database) const TO_SCHEMA_3: Step = Step {
    // Every Record and Relationship of schema 2 is valid on `default@1`.
    check: |_| Ok(()),
    sql: include_str!("to-schema-3.sql"),
    then: |connection| Ok(insert_default_1(connection)?),
};

/// Registers `default@1` from its frozen canonical JSON, as every board gets it, with no source.
pub(in crate::database) fn insert_default_1(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO scheme_versions (name, version, registered_at, definition, source)
         VALUES ('default', 1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?1, NULL)",
        [forge_records_app::scheme::DEFAULT_1_JSON],
    )?;
    Ok(())
}

/// Schema 2 as the release before Record Schemes made it, kept as it was.
#[cfg(test)]
pub(in crate::database) const SCHEMA_2: Schema = Schema {
    tables: &[
        include_str!("schema-2/projects.sql"),
        include_str!("schema-2/records.sql"),
        include_str!("schema-2/notes.sql"),
        include_str!("schema-2/forced_completions.sql"),
    ],
    migrations: &[super::TO_SCHEMA_2],
    seed: |_| Ok(()),
};

#[cfg(test)]
mod tests {
    use super::SCHEMA_2;
    use crate::database::open::{CURRENT, open_as};
    use forge_records_app::scheme::DEFAULT_1_JSON;
    use rusqlite::Connection;
    use std::{path::Path, time::Duration};

    const BUSY: Duration = Duration::from_millis(100);

    /// A board of schema 2 with every Record Type and every Kind, and Update Log entries with and
    /// without a Kind.
    const BOARD: &str = "
        INSERT INTO projects (id) VALUES ('api'), ('web');
        INSERT INTO records (id, record_type, body, status) VALUES
            (1, 'initiative', 'Initiative', 'open'),
            (2, 'spec', 'Spec', 'open'),
            (3, 'task', 'Task under the Spec', 'open'),
            (4, 'wayfinder', 'Wayfinder', 'open'),
            (5, 'task', 'Task under the Wayfinder', 'done'),
            (6, 'grilling', 'Grilling', 'open'),
            (7, 'generic', 'Generic', 'open'),
            (8, 'generic', 'Generic child', 'in_progress'),
            (9, 'generic', 'Generic under a Task', 'open');
        UPDATE records SET checkout_machine = 'box', checkout_path = '/work' WHERE id = 3;
        INSERT INTO record_projects (record_id, project_id) VALUES (2, 'api'), (3, 'api');
        INSERT INTO record_relationships (from_id, to_id, parent_id, child_id, kind) VALUES
            (2, 1, NULL, NULL, 'initiative'),
            (4, 1, NULL, NULL, 'initiative'),
            (3, 2, 2, 3, 'parent-child'),
            (5, 4, 4, 5, 'parent-child'),
            (6, 4, 4, 6, 'parent-child'),
            (8, 7, 7, 8, 'parent-child'),
            (9, 3, 3, 9, 'parent-child'),
            (3, 5, NULL, NULL, 'waits-for'),
            (7, 6, NULL, NULL, 'generated-by');
        INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id,
                                    relationship_kind) VALUES
            (1, 3, 1, 'created', NULL, NULL),
            (2, 3, 2, 'relationship-added', 2, 'parent-child'),
            (3, 2, 3, 'relationship-added', 3, 'parent-child'),
            (4, 3, 4, 'relationship-added', 5, 'waits-for'),
            (5, 2, 5, 'relationship-added', 1, 'initiative'),
            (6, 7, 6, 'relationship-added', 6, 'generated-by'),
            (7, 8, 7, 'relationship-removed', 7, 'parent-child'),
            (8, 8, 8, 'relationship-added', 7, NULL);
    ";

    fn rows(connection: &Connection, sql: &str) -> Vec<String> {
        let mut statement = connection.prepare(sql).unwrap();
        let columns = statement.column_count();
        statement
            .query_map([], |row| {
                (0..columns)
                    .map(|column| {
                        Ok(match row.get_ref(column)? {
                            rusqlite::types::ValueRef::Null => "null".to_owned(),
                            rusqlite::types::ValueRef::Integer(number) => number.to_string(),
                            value => value.as_str()?.to_owned(),
                        })
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map(|values| values.join(" "))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn migrated(path: &Path) -> Connection {
        let old = open_as(path, BUSY, &SCHEMA_2).unwrap();
        old.execute_batch(BOARD).unwrap();
        drop(old);
        open_as(path, BUSY, &CURRENT).unwrap()
    }

    #[test]
    fn every_record_of_schema_2_is_pinned_to_default_1() {
        let directory = tempfile::tempdir().unwrap();
        let connection = migrated(&directory.path().join("records.sqlite3"));

        assert_eq!(
            rows(
                &connection,
                "SELECT id, record_type, scheme_name, scheme_version, status, checkout_machine
                 FROM records ORDER BY id"
            ),
            [
                "1 initiative default 1 open null",
                "2 spec default 1 open null",
                "3 task default 1 open box",
                "4 wayfinder default 1 open null",
                "5 task default 1 done null",
                "6 grilling default 1 open null",
                "7 generic default 1 open null",
                "8 generic default 1 in_progress null",
                "9 generic default 1 open null",
            ]
        );
        let (definition, source): (String, Option<String>) = connection
            .query_row(
                "SELECT definition, source FROM scheme_versions
                 WHERE name = 'default' AND version = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(definition, DEFAULT_1_JSON);
        assert_eq!(source, None);
        assert_eq!(
            rows(&connection, "SELECT count(*) FROM scheme_versions"),
            ["1"]
        );
    }

    #[test]
    fn every_relationship_of_schema_2_keeps_its_behaviour_and_takes_its_default_1_kind() {
        let directory = tempfile::tempdir().unwrap();
        let connection = migrated(&directory.path().join("records.sqlite3"));

        assert_eq!(
            rows(
                &connection,
                "SELECT from_id, to_id, kind, behaviour FROM record_relationships
                 ORDER BY from_id, to_id"
            ),
            [
                "2 1 part-of group",
                "3 2 child-of tree",
                "3 5 waits-for prerequisite",
                "4 1 part-of group",
                "5 4 child-of tree",
                "6 4 child-of tree",
                "7 6 generated-by origin",
                "8 7 child-of tree",
                "9 3 child-of tree",
            ]
        );
        assert_eq!(
            rows(
                &connection,
                "SELECT id, kind, relationship_kind FROM record_updates ORDER BY id"
            ),
            [
                "1 created null",
                "2 relationship-added child-of",
                "3 relationship-added child-of",
                "4 relationship-added waits-for",
                "5 relationship-added part-of",
                "6 relationship-added generated-by",
                "7 relationship-removed child-of",
                "8 relationship-added null",
            ]
        );
    }

    #[test]
    fn a_migrated_board_keeps_one_tree_parent_and_one_group_per_kind() {
        let directory = tempfile::tempdir().unwrap();
        let connection = migrated(&directory.path().join("records.sqlite3"));

        let second_parent = connection.execute(
            "INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
             VALUES (3, 4, 'child-of', 'tree')",
            [],
        );
        let second_initiative = connection.execute(
            "INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
             VALUES (2, 7, 'part-of', 'group')",
            [],
        );
        let unknown_behaviour = connection.execute(
            "INSERT INTO record_relationships (from_id, to_id, kind, behaviour)
             VALUES (2, 7, 'other', 'other')",
            [],
        );

        for refused in [second_parent, second_initiative, unknown_behaviour] {
            assert!(refused.is_err(), "{refused:?}");
        }
    }

    #[test]
    fn a_new_board_gets_the_same_default_1() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let migrated = migrated(&old.path().join("records.sqlite3"));
        let created = open_as(&new.path().join("records.sqlite3"), BUSY, &CURRENT).unwrap();

        let stored = "SELECT name, version, definition, source, typeof(registered_at)
                      FROM scheme_versions";
        assert_eq!(rows(&created, stored), rows(&migrated, stored));
        assert_eq!(rows(&created, stored).len(), 1);
    }
}
