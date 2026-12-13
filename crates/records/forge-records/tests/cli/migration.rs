//! A database of schema 1, which split Records and Projects by Workspace, becomes one board when
//! the daemon starts.
use crate::support::World;
use rusqlite::Connection;
use serde_json::json;
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
};

/// Schema 1 as its release made it, frozen.
const SCHEMA_1: [&str; 5] = [
    include_str!("../../../store/src/database/migration/schema-1/workspaces.sql"),
    include_str!("../../../store/src/database/migration/schema-1/projects.sql"),
    include_str!("../../../store/src/database/migration/schema-1/records.sql"),
    include_str!("../../../store/src/database/migration/schema-1/notes.sql"),
    include_str!("../../../store/src/database/migration/schema-1/forced_completions.sql"),
];

/// A World with no daemon yet, whose store is of schema 1 and holds `rows`.
fn world_with(rows: &str) -> World {
    let world = World::without_daemon();
    DirBuilder::new()
        .mode(0o700)
        .create(world.daemon_directory())
        .unwrap();
    let connection = Connection::open(world.database()).unwrap();
    for tables in SCHEMA_1 {
        connection.execute_batch(tables).unwrap();
    }
    connection.execute_batch(rows).unwrap();
    connection
        .execute_batch("PRAGMA application_id = 0x52434453; PRAGMA user_version = 1;")
        .unwrap();
    connection.close().unwrap();
    world
}

fn backups(world: &World) -> Vec<PathBuf> {
    fs::read_dir(world.daemon_directory().join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn a_board_of_two_workspaces_becomes_one_when_the_daemon_starts() {
    let mut world = world_with(
        "INSERT INTO workspaces VALUES ('factory'), ('personal');
         INSERT INTO projects VALUES ('factory', 'forge', 'git@example.test:forge.git'),
                                     ('personal', 'notes', NULL);
         INSERT INTO records (id, record_type, workspace_id, body, status, completion_resolution,
                              checkout_machine, checkout_path)
             VALUES (3, 'spec', 'factory', 'Plan', 'in_progress', NULL, NULL, NULL),
                    (7, 'task', 'factory', 'Step', 'done', 'Built', 'al', '/work/forge'),
                    (9, 'task', 'personal', 'Write', 'open', NULL, NULL, NULL);
         INSERT INTO record_projects VALUES (3, 'factory', 'forge'), (7, 'factory', 'forge'),
                                            (9, 'personal', 'notes');
         INSERT INTO record_relationships VALUES (7, 3, 3, 7, 'parent-child');
         INSERT INTO record_updates (id, record_id, created_at_millis, kind)
             VALUES (1, 3, 10, 'created'), (2, 7, 11, 'created'), (3, 9, 12, 'created');",
    );
    let before = fs::read(world.database()).unwrap();

    world.start();

    let person = world.person();
    assert_eq!(
        person.json(&["project", "list"]),
        json!({"projects": [
            {"id": "forge", "remote_url": "git@example.test:forge.git"},
            {"id": "notes", "remote_url": null},
        ]})
    );
    let step = person.json(&["record", "show", "7"]);
    assert_eq!(step["project_scope"], json!(["forge"]));
    assert_eq!(step["status"], "done");
    assert_eq!(step["completion_resolution"], "Built");
    assert_eq!(
        step["checkout"],
        json!({"machine": "al", "path": "/work/forge"})
    );
    assert_eq!(step["relationships"][0]["parent_id"], 3);
    let updates = person.json(&["record", "updates", "9"]);
    assert_eq!(updates["updates"][0]["created_at_millis"], 12);

    // Work of the two old Workspaces can now be linked, and numbering goes on.
    person.json(&["record", "relate", "9", "--kind", "waits-for", "--to", "7"]);
    let new = person.json(&["task", "open", "--body", "New", "--project", "notes"]);
    assert_eq!(new["id"], 10);

    let [backup] = &backups(&world)[..] else {
        panic!("{:?}", backups(&world));
    };
    assert_eq!(fs::read(backup).unwrap().len(), before.len());

    // The next start has nothing to do.
    world.stop();
    world.start();
    assert_eq!(backups(&world).len(), 1);
}

/// Two Projects must never become one silently, whatever they have in common.
#[test]
fn a_slug_in_two_workspaces_refuses_the_migration_and_changes_nothing() {
    let world = world_with(
        "INSERT INTO workspaces VALUES ('factory'), ('personal');
         INSERT INTO projects VALUES ('factory', 'forge', NULL), ('personal', 'forge', NULL);",
    );
    let before = fs::read(world.database()).unwrap();
    let directory = world.daemon_directory();

    let failure = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);

    assert_eq!(failure.code, 8, "{failure:?}");
    assert!(
        failure.stderr.contains("forge-records: migration-failed: "),
        "{failure:?}"
    );
    assert_eq!(fs::read(world.database()).unwrap(), before);
    assert_eq!(backups(&world).len(), 1);
}
