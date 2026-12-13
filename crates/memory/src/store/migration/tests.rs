//! Opening a database of an older schema, with made-up schemas: forge-memory' first has nothing
//! to migrate from.
use crate::{
    failure::{Failure, Word},
    store::{Store, open::Schema},
};
use rusqlite::Connection;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

const TABLES: &[&str] = &["
    CREATE TABLE people (name TEXT PRIMARY KEY NOT NULL) STRICT;
    CREATE TABLE letters (
        body TEXT NOT NULL UNIQUE,
        sender TEXT NOT NULL REFERENCES people (name)
    ) STRICT;
    INSERT INTO people VALUES ('planner');
    INSERT INTO letters VALUES ('hello', 'planner');
"];

/// Rebuilds a table that another refers to, as `SQLite` needs for most changes.
const ADD_AGES: &str = "
    CREATE TABLE new_people (name TEXT PRIMARY KEY NOT NULL, age INTEGER NOT NULL) STRICT;
    INSERT INTO new_people SELECT name, 7 FROM people;
    DROP TABLE people;
    ALTER TABLE new_people RENAME TO people;
";

const fn schema(migrations: &'static [&'static str]) -> Schema {
    Schema {
        tables: TABLES,
        migrations,
    }
}

const FIRST: Schema = schema(&[]);

/// A directory with a database of the first schema.
struct Directory(tempfile::TempDir);

impl Directory {
    fn new() -> Self {
        let directory = Self(tempfile::tempdir().unwrap());
        directory.open(&FIRST).unwrap();
        directory
    }

    fn open(&self, schema: &Schema) -> Result<Store, Failure> {
        Store::open_as(self.0.path(), Duration::from_millis(100), schema)
    }

    fn database(&self) -> PathBuf {
        self.0.path().join("memory.sqlite3")
    }

    /// The database, with no transaction unfinished.
    fn bytes(&self) -> Vec<u8> {
        assert!(!self.0.path().join("memory.sqlite3-journal").exists());
        fs::read(self.database()).unwrap()
    }

    fn backups(&self) -> Vec<PathBuf> {
        let Ok(backups) = fs::read_dir(self.0.path().join("backups")) else {
            return Vec::new();
        };
        let mut backups: Vec<_> = backups.map(|entry| entry.unwrap().path()).collect();
        backups.sort();
        backups
    }

    /// Opens it with a schema it cannot be moved to.
    fn failed(&self, schema: &Schema) -> Failure {
        let before = self.bytes();
        let failure = self.open(schema).err().expect("a failed migration");
        assert_eq!(self.bytes(), before);
        assert_eq!(failure.word, Word::MigrationFailed, "{failure}");
        let pointer = " See Restore a backup in crates/memory/README.md of the Forge repository.";
        assert!(failure.message.ends_with(pointer), "{failure}");
        assert_eq!(failure.hint.as_deref(), Some("forgeup rollback memory"));
        failure
    }
}

fn text(path: &Path, sql: &str) -> String {
    Connection::open(path)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn an_older_schema_is_backed_up_and_migrated() {
    let directory = Directory::new();
    let second = schema(&[ADD_AGES]);
    let before = directory.bytes();

    let store = directory.open(&second).unwrap();

    let connection = store.connection.lock().unwrap();
    let migrated: String = connection
        .query_row(
            "SELECT format('%s %d %s', name, age, body) FROM people
             JOIN letters ON sender = name",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(migrated, "planner 7 hello");
    // References are checked again once it is open.
    connection
        .execute("INSERT INTO letters VALUES ('bye', 'nobody')", [])
        .unwrap_err();
    drop(connection);
    drop(store);
    let [backup] = &directory.backups()[..] else {
        panic!("{:?}", directory.backups());
    };
    assert_eq!(text(backup, "SELECT body FROM letters"), "hello");
    let mode = fs::metadata(backup.parent().unwrap()).unwrap().mode();
    assert_eq!(mode & 0o777, 0o700);
    // It is the old database whole, so it can be put back.
    fs::copy(backup, directory.database()).unwrap();
    directory.open(&FIRST).unwrap();
    assert_eq!(directory.bytes().len(), before.len());
}

#[test]
fn only_the_steps_that_are_missing_run_and_every_backup_is_kept() {
    const ADD_PLACES: &str = "ALTER TABLE people ADD COLUMN place TEXT NOT NULL DEFAULT 'home'";
    let directory = Directory::new();
    directory.open(&schema(&[ADD_AGES])).unwrap();
    let first = directory.backups();
    let third = schema(&[ADD_AGES, ADD_PLACES]);
    // Twice, because a database that needs nothing is not backed up.
    directory.open(&third).unwrap();
    directory.open(&third).unwrap();

    assert_eq!(
        text(&directory.database(), "SELECT place FROM people"),
        "home"
    );
    let second = directory.backups();
    assert_eq!((first.len(), second.len()), (1, 2));
    assert!(second.contains(&first[0]));

    // Two steps at once end in the same place.
    let directory = Directory::new();
    directory.open(&third).unwrap();
    assert_eq!(directory.backups().len(), 1);
    assert_eq!(
        text(&directory.database(), "SELECT place FROM people"),
        "home"
    );
}

#[test]
fn a_failing_step_leaves_the_database_unchanged_and_the_backup_in_place() {
    let directory = Directory::new();
    let failure = directory.failed(&schema(&[ADD_AGES, "INSERT INTO nowhere VALUES (1)"]));
    assert!(
        failure.message.contains("from schema 1 to schema 3"),
        "{failure}"
    );
    assert!(failure.message.contains("no such table"), "{failure}");
    let [backup] = &directory.backups()[..] else {
        panic!("{:?}", directory.backups());
    };
    let name = backup.file_name().unwrap().to_str().unwrap();
    assert!(failure.message.contains(name), "{failure}");
    assert_eq!(text(backup, "SELECT body FROM letters"), "hello");
    // Its own code, which no other failure has.
    assert_eq!(failure.word.exit_code(), 8);
    // The forge-memory before the upgrade still works with it.
    directory.open(&FIRST).unwrap();
}

#[test]
fn a_migration_that_breaks_references_is_undone() {
    let directory = Directory::new();
    let failure = directory.failed(&schema(&["DELETE FROM people"]));
    assert!(failure.message.contains("references"), "{failure}");
    assert_eq!(directory.backups().len(), 1);
}

#[test]
fn a_migration_that_breaks_the_database_is_undone() {
    let directory = Directory::new();
    // A column that says it has no gaps, over one that has.
    let failure = directory.failed(&schema(&["
        ALTER TABLE people ADD COLUMN age INTEGER;
        PRAGMA writable_schema = ON;
        UPDATE sqlite_schema SET sql = replace(sql, 'age INTEGER', 'age INTEGER NOT NULL');
        PRAGMA writable_schema = RESET;
    "]));
    assert!(failure.message.contains("integrity"), "{failure}");
    assert_eq!(directory.backups().len(), 1);
}

#[test]
fn a_backup_that_is_not_sound_stops_the_migration() {
    let directory = Directory::new();
    // Damages an index, which the check at every start does not compare with its table.
    let mut bytes = directory.bytes();
    let index = bytes.windows(5).rposition(|at| at == b"hello").unwrap();
    bytes[index] = b'j';
    fs::write(directory.database(), bytes).unwrap();

    let failure = directory.failed(&schema(&[ADD_AGES]));
    assert!(failure.message.contains("backup"), "{failure}");
    // What is not a backup does not stay to look like one.
    assert_eq!(directory.backups(), Vec::<PathBuf>::new());
    directory.open(&FIRST).unwrap();
}

#[test]
fn an_unfinished_backup_is_made_again() {
    let directory = Directory::new();
    let backups = directory.0.path().join("backups");
    fs::create_dir(&backups).unwrap();
    fs::write(backups.join("unfinished"), "half").unwrap();
    fs::write(backups.join("unfinished-journal"), "half").unwrap();
    fs::write(backups.join("made-by-hand"), "mail").unwrap();

    directory.open(&schema(&[ADD_AGES])).unwrap();

    let [by_hand, made] = &directory.backups()[..] else {
        panic!("{:?}", directory.backups());
    };
    assert_eq!(fs::read(by_hand).unwrap(), b"mail");
    assert_eq!(text(made, "SELECT body FROM letters"), "hello");
}

#[test]
fn a_backup_that_cannot_be_made_stops_the_migration() {
    let directory = Directory::new();
    fs::write(directory.0.path().join("backups"), "in the way").unwrap();
    directory.failed(&schema(&[ADD_AGES]));
}

#[test]
fn a_damaged_older_database_is_refused_before_it_is_backed_up() {
    let directory = Directory::new();
    let mut bytes = directory.bytes();
    let page = 4096..4196;
    bytes[page].fill(0xff);
    fs::write(directory.database(), &bytes).unwrap();

    let refused = directory.open(&schema(&[ADD_AGES])).err().unwrap();

    assert_eq!(refused.word, Word::StoreRefused, "{refused}");
    assert_eq!(directory.bytes(), bytes);
    assert!(!directory.0.path().join("backups").exists());
}

#[test]
fn a_migration_interrupted_by_a_crash_is_done_again() {
    let (before, crashed) = (Directory::new(), Directory(tempfile::tempdir().unwrap()));
    let mut connection = Connection::open(before.database()).unwrap();
    let transaction = connection.transaction().unwrap();
    // Enough to reach the file before the commit.
    transaction
        .execute_batch(
            "PRAGMA cache_size = 1;
             UPDATE letters SET body = 'changed';
             PRAGMA user_version = 2;
             CREATE TABLE fill (x);
             WITH RECURSIVE more (n) AS (VALUES (1) UNION ALL SELECT n + 1 FROM more LIMIT 2000)
             INSERT INTO fill SELECT randomblob(1000) FROM more;",
        )
        .unwrap();
    for name in ["memory.sqlite3", "memory.sqlite3-journal"] {
        fs::copy(before.0.path().join(name), crashed.0.path().join(name)).unwrap();
    }
    assert!(fs::metadata(crashed.database()).unwrap().len() > 1_000_000);

    crashed.open(&schema(&[ADD_AGES])).unwrap();

    assert_eq!(
        text(
            &crashed.database(),
            "SELECT format('%s %d', body, age) FROM letters, people"
        ),
        "hello 7"
    );
    assert_eq!(crashed.backups().len(), 1);
}

/// Runs something and returns what it logged.
fn logged(run: impl FnOnce()) -> String {
    let (mut reader, writer) = std::io::pipe().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(std::sync::Mutex::new(writer))
        .finish();
    let subscriber = tracing::Dispatch::new(subscriber);
    // With a single subscriber, an event that another test's thread reaches first counts as
    // wanted by nobody, for this thread too.
    let _second = tracing::Dispatch::new(tracing_subscriber::registry());
    tracing::dispatcher::with_default(&subscriber, run);
    drop(subscriber);
    let mut log = String::new();
    std::io::Read::read_to_string(&mut reader, &mut log).unwrap();
    log
}

#[test]
fn a_migration_is_logged_with_its_backup_and_result() {
    let directory = Directory::new();
    let log = logged(|| drop(directory.open(&schema(&[ADD_AGES])).unwrap()));
    let name = directory.backups()[0].file_name().unwrap().to_owned();
    let name = name.to_str().unwrap();
    for expected in ["migrating from=1 to=2", name, "migrated from=1 to=2"] {
        assert!(log.contains(expected), "no {expected} in: {log}");
    }

    let directory = Directory::new();
    let log = logged(|| drop(directory.failed(&schema(&["INSERT INTO nowhere VALUES (1)"]))));
    assert!(log.contains("migration failed from=1 to=2"), "{log}");
    assert!(!log.contains("migrated"), "{log}");

    let log = logged(|| drop(directory.open(&FIRST).unwrap()));
    assert_eq!(log, "");
}
