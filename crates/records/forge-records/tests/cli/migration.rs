//! A database of an older schema is moved to the current one when the daemon starts. Schema 1, which
//! split Records and Projects by Workspace, becomes one board.
use crate::support::World;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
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

/// A board with some of everything that schema 1 could hold, in two Workspaces.
const BOARD: &str = include_str!("migration/board.sql");

/// What the release of schema 1 showed of that board, by command.
// Changed: every Record names `default@1` and carries the `capabilities` of its type, links are
// `{kind, behaviour, from_id, to_id}` without `parent_id` and `child_id`, and `parent-child` and
// `initiative` are `child-of` and `part-of`, in links and in the Update Log. A link has the type and
// title of both its ends, and an entry of the Update Log with a `related_record_id` has that
// Record's `related_record_type`.
const SHOWN: &str = include_str!("migration/board.json");

/// Schema 3 as its release made it, frozen.
const SCHEMA_3: [&str; 5] = [
    include_str!("../../../store/src/database/migration/schema-3/projects.sql"),
    include_str!("../../../store/src/database/migration/schema-3/schemes.sql"),
    include_str!("../../../store/src/database/migration/schema-3/records.sql"),
    include_str!("../../../store/src/database/migration/schema-3/notes.sql"),
    include_str!("../../../store/src/database/migration/schema-3/forced_completions.sql"),
];

/// A board with some of everything that schema 3 could hold.
const BOARD_3: &str = include_str!("../../../store/src/database/migration/schema-3/board.sql");

/// What the release of schema 3 showed of that board, by command.
// Changed: a link has the type and title of both its ends, and an entry of the Update Log with a
// `related_record_id` has that Record's `related_record_type`. A `ready` entry has `blockers`.
const SHOWN_3: &str = include_str!("migration/board-3.json");

/// The definition of `default@1`, which every board of schema 3 has.
const DEFAULT_1: &str = include_str!("../../../app/src/scheme/default-1.json");

/// A World with no daemon yet, whose store is of schema 1 and holds `rows`.
fn world_with(rows: &str) -> World {
    world_of(1, &SCHEMA_1, rows)
}

/// A World with no daemon yet, whose store is of schema 3 and holds [`BOARD_3`].
fn world_of_schema_3() -> World {
    let rows = format!(
        "INSERT INTO scheme_versions
             VALUES ('default', 1, '2026-12-01T00:00:00.000Z', '{DEFAULT_1}', NULL);
         {BOARD_3}"
    );
    world_of(3, &SCHEMA_3, &rows)
}

fn world_of(schema: u32, tables: &[&str], rows: &str) -> World {
    let world = World::without_daemon();
    DirBuilder::new()
        .mode(0o700)
        .create(world.daemon_directory())
        .unwrap();
    let connection = Connection::open(world.database()).unwrap();
    for tables in tables {
        connection.execute_batch(tables).unwrap();
    }
    connection.execute_batch(rows).unwrap();
    connection
        .execute_batch(&format!(
            "PRAGMA application_id = 0x52434453; PRAGMA user_version = {schema};"
        ))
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

/// A database file without its header, where a copy counts its own changes.
fn contents(database: &[u8]) -> &[u8] {
    &database[100..]
}

/// Runs a command, given in words, with `--json`.
fn shown(world: &World, command: &str) -> Value {
    let words: Vec<&str> = command.split(' ').collect();
    world.person().json(&words)
}

#[test]
fn everything_on_a_board_of_schema_1_is_kept() {
    let mut world = world_with(BOARD);
    let old = fs::read(world.database()).unwrap();

    world.start();

    let expected: BTreeMap<String, Value> = serde_json::from_str(SHOWN).unwrap();
    assert_eq!(expected.len(), 12 * 5);
    for (command, expected) in &expected {
        assert_eq!(&shown(&world, command), expected, "{command}");
    }
    let url = "git@example.test:forge.git";
    assert_eq!(
        shown(&world, "project list"),
        json!({"projects": [
            {"id": "Forge", "remote_url": null},
            {"id": "forge", "remote_url": url},
            {"id": "life-engine", "remote_url": null},
            {"id": "notes", "remote_url": url},
        ]})
    );
    let records = shown(&world, "record list");
    let ids: Vec<u64> = records["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| record["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, [44, 43, 42, 41, 8, 7, 6, 5, 4, 3, 2, 1]);

    // The old database is kept whole.
    let [backup] = &backups(&world)[..] else {
        panic!("{:?}", backups(&world));
    };
    assert!(
        contents(&fs::read(backup).unwrap()) == contents(&old),
        "the backup is another database"
    );

    // The next start has nothing to do.
    world.stop();
    world.start();
    assert_eq!(backups(&world).len(), 1);
}

#[test]
fn everything_on_a_board_of_schema_3_is_kept() {
    let mut world = world_of_schema_3();
    let old = fs::read(world.database()).unwrap();

    world.start();

    let expected: BTreeMap<String, Value> = serde_json::from_str(SHOWN_3).unwrap();
    assert_eq!(expected.len(), 6 + 13 * 5);
    for (command, expected) in &expected {
        assert_eq!(&shown(&world, command), expected, "{command}");
    }

    // The old database is kept whole.
    let [backup] = &backups(&world)[..] else {
        panic!("{:?}", backups(&world));
    };
    let name = backup.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("schema-3-"), "{name}");
    assert!(
        contents(&fs::read(backup).unwrap()) == contents(&old),
        "the backup is another database"
    );
}

/// Records opened before scopes could change can change theirs too, whatever their Scheme Version.
/// Their logs name the Project as history, and don't hold on to it.
#[test]
fn a_record_from_a_board_of_schema_3_can_gain_and_lose_a_project() {
    let mut world = world_of_schema_3();
    world.start();
    let records = [(4, "wayfinder", 1), (9, "epic", 2)];
    let newest = |record: u64| -> Vec<Value> {
        let updates = shown(&world, &format!("record updates {record}"));
        updates["updates"].as_array().unwrap()[..2]
            .iter()
            .map(|update| json!([update["kind"], update["project_id"]]))
            .collect()
    };
    let entries = [
        json!(["project-removed", "unused"]),
        json!(["project-added", "unused"]),
    ];
    for (record, record_type, version) in records {
        let before = shown(&world, &format!("record show {record}"));
        assert_eq!(before["scheme"]["version"], version);
        assert_eq!(before["project_scope"], json!(["api", "web"]));

        for (verb, scope) in [
            ("add", json!(["api", "unused", "web"])),
            ("remove", json!(["api", "web"])),
        ] {
            let changed = shown(&world, &format!("record project {verb} {record} unused"));
            assert_eq!(
                changed,
                json!({"record": record, "record_type": record_type, "project_scope": scope, "changed": true})
            );
            let after = shown(&world, &format!("record show {record}"));
            assert_eq!(after["project_scope"], scope);
        }
        assert_eq!(newest(record), entries);
    }

    world.person().run(&["project", "remove", "unused"]).ok();
    for (record, _, _) in records {
        assert_eq!(newest(record), entries);
    }
}

/// A migrated Record names its Scheme Version, and its links read from the dependent side.
#[test]
fn a_migrated_record_is_shown_on_default_1() {
    let mut world = world_with(BOARD);
    world.start();

    let shown = world.person().run(&["record", "show", "2"]).ok();

    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "wayfinder 2 (open, default@1)");
    // Changed: a link names both types, and the title of the other end.
    for link in [
        "Relationship part-of wayfinder 2 -> initiative 1 (Initiative of two Projects)",
        "Relationship child-of grilling 3 (Which way?) -> wayfinder 2",
        "Relationship child-of task 4 (Explore) -> wayfinder 2",
        "Relationship generated-by spec 5 (Spec) -> wayfinder 2",
    ] {
        assert!(lines.contains(&link), "{link}: {shown}");
    }
    let listed = world
        .person()
        .run(&["record", "list", "--type", "wayfinder"])
        .ok();
    assert!(
        listed.starts_with("wayfinder 2 (open, default@1)\n"),
        "{listed}"
    );
}

/// Entries from before ADR-0004 did not name their Kind. The Update Log shows them without one,
/// among all the others, and never fills it in.
#[test]
fn entries_without_a_kind_are_shown_without_one_after_the_migration() {
    let mut world = world_with(&format!(
        "{BOARD}
         INSERT INTO record_updates (id, record_id, created_at_millis, kind, related_record_id)
             VALUES (64, 8, 1700000046500, 'relationship-added', 7),
                    (65, 8, 1700000048500, 'relationship-removed', 7);"
    ));
    world.start();
    let board = Connection::open(world.database()).unwrap();
    // Changes whenever another connection commits a change to the board.
    let version = || -> i64 {
        board
            .pragma_query_value(None, "data_version", |row| row.get(0))
            .unwrap()
    };
    let before = version();

    let text = world.person().run(&["record", "updates", "8"]).ok();
    let updates = shown(&world, "record updates 8");

    let entries: Vec<&str> = text
        .lines()
        .map(|line| line.splitn(4, ' ').nth(3).unwrap())
        .collect();
    assert_eq!(entries.len(), 7, "{text}");
    // Changed: an entry names the related Record's type, where it said `Record`.
    assert_eq!(entries[0], "relationship-removed task 7 (generated-by)");
    assert_eq!(entries[1], "relationship-added task 7 (generated-by)");
    assert_eq!(entries[2], "relationship-removed task 7");
    assert!(entries[3].starts_with("reopened "), "{text}");
    assert_eq!(entries[4], "status-transition open -> done");
    assert_eq!(entries[5], "relationship-added task 7");
    assert_eq!(entries[6], "created");
    let updates: Vec<Value> = updates["updates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|update| {
            assert!(
                update
                    .as_object()
                    .unwrap()
                    .contains_key("relationship_kind")
            );
            json!([
                update["id"],
                update["kind"],
                update["related_record_id"],
                update["relationship_kind"]
            ])
        })
        .collect();
    assert_eq!(
        updates,
        [
            json!([52, "relationship-removed", 7, "generated-by"]),
            json!([50, "relationship-added", 7, "generated-by"]),
            json!([65, "relationship-removed", 7, null]),
            json!([48, "reopened", null, null]),
            json!([47, "status-transition", null, null]),
            json!([64, "relationship-added", 7, null]),
            json!([46, "created", null, null]),
        ]
    );

    assert_eq!(
        version(),
        before,
        "reading the Update Log wrote to the board"
    );
    let without_a_kind: i64 = board
        .query_row(
            "SELECT count(*) FROM record_updates
             WHERE id IN (64, 65) AND relationship_kind IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(without_a_kind, 2);
}

/// Only a missing Kind is let through: one that is no Kind name still fails the read.
#[test]
fn an_entry_whose_kind_is_no_kind_name_is_still_an_error() {
    for entry in ["relationship-added", "relationship-removed"] {
        let mut world = world_with(BOARD);
        world.start();
        world.stop();
        let board = Connection::open(world.database()).unwrap();
        board
            .execute(
                "INSERT INTO record_updates
                     (record_id, created_at_millis, kind, related_record_id, relationship_kind)
                 VALUES (8, 1700000099000, ?1, 7, 'Not a Kind')",
                [entry],
            )
            .unwrap();
        board.close().unwrap();
        world.start();

        let read = world.person().run(&["record", "updates", "8"]);

        read.refused(1, "storage");
    }
}

/// Every number is the one the older release would have given next.
#[test]
fn numbering_goes_on_after_the_migration() {
    let mut world = world_with(BOARD);
    world.start();
    let person = world.person();

    // Its Records were in two Workspaces, which schema 1 could not link.
    person.json(&["record", "relate", "8", "--kind", "waits-for", "--to", "44"]);
    assert_eq!(shown(&world, "record updates 8")["updates"][0]["id"], 64);

    let note = ["--message", "New"];
    let numbered = |command: &[&str]| person.json(command)["id"].clone();
    // Changed: every type opens with `record open --type`.
    let task = [
        "record",
        "open",
        "--type",
        "task",
        "--body",
        "New",
        "--project",
        "notes",
    ];
    assert_eq!(numbered(&task), 45);
    person.json(&[&["record", "comment", "45"], &note[..]].concat());
    let comments = shown(&world, "record comments 45");
    assert_eq!(comments["comments"][0]["id"], 3);
    // 3 was a Check that is deleted.
    let check = ["record", "check", "add", "45", "--name", "Tests"];
    let verdict = ["--verdict", "pass"];
    assert_eq!(numbered(&[&check[..], &verdict, &note].concat()), 4);
    let finding = ["record", "finding", "raise", "45"];
    assert_eq!(numbered(&[&finding[..], &note].concat()), 3);
    let findings = shown(&world, "record finding list 45");
    assert_eq!(findings[0]["activities"][0]["id"], 6);
}

/// Two Projects must never become one silently, whatever they have in common.
#[test]
fn slugs_in_several_workspaces_refuse_the_migration_and_are_all_named() {
    let world = world_with(
        "INSERT INTO workspaces VALUES ('factory'), ('personal'), ('spare');
         INSERT INTO projects VALUES
             ('factory', 'api', 'git@example.test:api.git'),
             ('personal', 'api', 'git@example.test:api.git'),
             ('factory', 'forge', NULL),
             ('personal', 'forge', 'git@example.test:forge.git'),
             ('spare', 'forge', 'git@example.test:other.git'),
             ('factory', 'once', NULL),
             ('personal', 'Once', NULL);",
    );
    let before = fs::read(world.database()).unwrap();
    let directory = world.daemon_directory();

    let message = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);

    let [backup] = &backups(&world)[..] else {
        panic!("{:?}", backups(&world));
    };
    assert_eq!(message.code, 8, "{message:?}");
    let failure = message
        .stderr
        .lines()
        .find_map(|line| line.strip_prefix("forge-records: migration-failed: "))
        .unwrap_or_else(|| panic!("{message:?}"));
    let expected = format!(
        // Changed: the migration now goes on to schema 4.
        "records.sqlite3 could not be moved from schema 1 to schema 4 (a Slug becomes a Project Id, \
         and these Slugs are each in several Workspaces: \
         api in factory with Remote URL \"git@example.test:api.git\" \
         and in personal with Remote URL \"git@example.test:api.git\"; \
         forge in factory with no Remote URL \
         and in personal with Remote URL \"git@example.test:forge.git\" \
         and in spare with Remote URL \"git@example.test:other.git\"). \
         It was left unchanged, and backups/{} is a copy of it. \
         See Restore a backup in crates/records/README.md of the Forge repository.",
        backup.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(failure, expected);
    assert!(
        fs::read(world.database()).unwrap() == before,
        "the database changed"
    );
    assert!(
        contents(&fs::read(backup).unwrap()) == contents(&before),
        "the backup is another database"
    );
}

/// A Remote URL is stored as typed, so it may hold a password or a token, which must reach neither
/// the failure nor the log.
#[test]
fn a_refused_migration_names_remote_urls_without_their_credentials() {
    let world = world_with(
        "INSERT INTO workspaces VALUES ('a'), ('b'), ('c'), ('d'), ('e'), ('f');
         INSERT INTO projects VALUES
             ('a', 'forge', 'https://me:s3cret@example.test/me/forge.git'),
             ('b', 'forge', 'https://s3cret@example.test:8443/forge.git?ref=a@b'),
             ('c', 'forge', 'https://me:s3cr@t:s3cret@example.test/forge.git'),
             ('d', 'forge', 'me:s3cret@example.test/forge.git'),
             ('e', 'forge', 'git@example.test:forge.git'),
             ('f', 'forge', 'https://example.test/@me/forge.git');",
    );
    let directory = world.daemon_directory();

    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", directory.to_str().unwrap()]);

    assert_eq!(ran.code, 8, "{ran:?}");
    let logged = ran
        .stderr
        .lines()
        .find(|line| line.contains("migration failed"));
    assert!(
        logged.is_some_and(|line| line.contains("example.test")),
        "{ran:?}"
    );
    for part in ["s3cr", "me:"] {
        assert!(!ran.stderr.contains(part), "{part}: {ran:?}");
        assert!(!ran.stdout.contains(part), "{part}: {ran:?}");
    }
    assert!(
        ran.stderr.contains(
            "forge in a with Remote URL \"https://example.test/me/forge.git\" \
             and in b with Remote URL \"https://example.test:8443/forge.git?ref=a@b\" \
             and in c with Remote URL \"https://example.test/forge.git\" \
             and in d with Remote URL \"example.test/forge.git\" \
             and in e with Remote URL \"git@example.test:forge.git\" \
             and in f with Remote URL \"https://example.test/@me/forge.git\")"
        ),
        "{ran:?}"
    );
}
