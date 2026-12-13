//! Creating and opening the database.
use super::{
    Store,
    checks::{self, APPLICATION_ID, unusable},
    migration,
};
use crate::{failure::Failure, paths::DATABASE};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::Path,
    sync::Mutex,
    time::Duration,
};

/// The schema this forge-memory uses, stored as the database's `user_version`.
pub(crate) const SCHEMA: u32 = CURRENT.number();

/// The whole schema, one file per capability, in dependency order.
const TABLES: &[&str] = &[
    include_str!("schema/projects.sql"),
    include_str!("schema/memories.sql"),
];

const CURRENT: Schema = Schema {
    tables: TABLES,
    migrations: &[],
};

/// A schema and the way to it.
pub(super) struct Schema {
    /// What a new database gets.
    pub(super) tables: &'static [&'static str],
    /// What takes a database from each earlier schema to the next one, starting with schema 1.
    /// A step runs in a transaction that also runs the others, with references unchecked until
    /// its end, so that it can rebuild tables.
    pub(super) migrations: &'static [&'static str],
}

impl Schema {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "nobody writes that many migrations"
    )]
    pub(super) const fn number(&self) -> u32 {
        1 + self.migrations.len() as u32
    }
}

impl Store {
    /// Opens the database in a directory whose lock the caller holds, creating it if it is
    /// missing and migrating it if it is older. Any other is refused untouched.
    pub(crate) fn open(directory: &Path, busy: Duration) -> Result<Self, Failure> {
        Self::open_as(directory, busy, &CURRENT)
    }

    pub(super) fn open_as(
        directory: &Path,
        busy: Duration,
        schema: &Schema,
    ) -> Result<Self, Failure> {
        let path = directory.join(DATABASE);
        if !checks::exists(&path)? {
            checks::nothing_remains(directory)?;
            create(directory, &path, busy, schema)?;
        }
        checks::header(&path, schema.number())?;
        let mut connection = connect(&path, busy).map_err(|error| unusable(&error))?;
        let found = checks::contents(&connection, schema.number())?;
        configure(&connection).map_err(|error| unusable(&error))?;
        if found != schema.number() {
            migration::migrate(&mut connection, directory, found, schema)?;
        }
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }
}

/// Builds the database beside its place and moves it there whole, so that an interrupted
/// creation is not mistaken for a foreign database.
fn create(directory: &Path, path: &Path, busy: Duration, schema: &Schema) -> Result<(), Failure> {
    let unfinished = directory.join(format!("{DATABASE}.new"));
    discard(&unfinished).map_err(|error| unusable(&error))?;
    File::create_new(&unfinished).map_err(|error| unusable(&error))?;
    build(&unfinished, busy, schema).map_err(|error| unusable(&error))?;
    fs::rename(&unfinished, path)
        .and_then(|()| File::open(directory)?.sync_all())
        .map_err(|error| unusable(&error))
}

/// Removes an unfinished database and its journal, if there are any.
pub(super) fn discard(unfinished: &Path) -> io::Result<()> {
    let mut journal = unfinished.as_os_str().to_owned();
    journal.push("-journal");
    for leftover in [unfinished, Path::new(&journal)] {
        match fs::remove_file(leftover) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn build(path: &Path, busy: Duration, schema: &Schema) -> rusqlite::Result<()> {
    let mut connection = connect(path, busy)?;
    configure(&connection)?;
    let transaction = connection.transaction()?;
    for tables in schema.tables {
        transaction.execute_batch(tables)?;
    }
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.pragma_update(None, "user_version", schema.number())?;
    transaction.commit()?;
    connection.close().map_err(|(_, error)| error)
}

/// Opens a file without reading it.
pub(super) fn connect(path: &Path, busy: Duration) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(busy)?;
    Ok(connection)
}

fn configure(connection: &Connection) -> rusqlite::Result<()> {
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    // What is removed or replaced is overwritten in the file, not only forgotten.
    connection.pragma_update(None, "secure_delete", true)?;
    // A rewrite of the database makes a copy first. It stays out of the directory for temporary files.
    connection.pragma_update(None, "temp_store", "MEMORY")?;
    connection.pragma_update(None, "foreign_keys", true)
}

#[cfg(test)]
mod tests {
    use super::Store;
    use std::time::Duration;

    #[test]
    fn a_connection_is_durable_checks_references_and_overwrites_what_it_deletes() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path(), Duration::from_secs(5)).unwrap();
        let connection = store.connection.lock().unwrap();
        let setting = |name: &str| -> String {
            connection
                .query_row(
                    &format!("SELECT CAST({name} AS TEXT) FROM pragma_{name}"),
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert_eq!(setting("journal_mode"), "delete");
        // 2 is FULL.
        assert_eq!(setting("synchronous"), "2");
        assert_eq!(setting("foreign_keys"), "1");
        assert_eq!(setting("secure_delete"), "1");
        // 2 is MEMORY.
        assert_eq!(setting("temp_store"), "2");
        let busy: u32 = connection
            .query_row("SELECT timeout FROM pragma_busy_timeout", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(busy, 5000);
    }

    /// The rules that the database itself holds, whatever the daemon's code does.
    #[test]
    fn the_schema_refuses_what_breaks_its_rules() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path(), Duration::from_secs(5)).unwrap();
        let connection = store.connection.lock().unwrap();
        let run = |sql: &str| connection.execute_batch(sql);
        run("
            INSERT INTO projects VALUES ('forge');
            INSERT INTO memories (summary, created, written) VALUES ('first', 1, 1), ('second', 1, 1);
            INSERT INTO project_scopes VALUES (1, 'forge');
            INSERT INTO confirmations (memory, at) VALUES (1, 2), (1, 2);
        ")
        .unwrap();
        let long = |count: usize| "é".repeat(count);
        let memory = |summary: &str, body: &str, author: &str| {
            format!(
                "INSERT INTO memories (summary, body, author, created, written)
                 VALUES ('{summary}', '{body}', '{author}', 1, 1)"
            )
        };
        for refused in [
            // A Summary that another Memory has.
            &memory("first", "b", "a"),
            // Text that is missing or over its limit.
            &memory("", "b", "a"),
            &memory(&long(201), "b", "a"),
            &memory("new", "", "a"),
            &memory("new", &long(2049), "a"),
            &memory("new", "b", &long(101)),
            // References to nothing, and what would leave one.
            "INSERT INTO project_scopes VALUES (1, 'pixelgen')",
            "INSERT INTO project_scopes VALUES (3, 'forge')",
            "INSERT INTO confirmations (memory, at) VALUES (3, 1)",
            "DELETE FROM projects WHERE id = 'forge'",
            // A Project twice in one Project Scope.
            "INSERT INTO project_scopes VALUES (1, 'forge')",
        ] {
            let error = run(refused).expect_err(refused);
            assert_eq!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::ConstraintViolation),
                "{refused}: {error}"
            );
        }
        // At their limits: characters for a Summary and an author, bytes for a Body.
        run(&memory(&long(200), &long(2048), &long(100))).unwrap();
    }

    #[test]
    fn a_removed_memory_takes_its_scope_and_confirmations_and_its_id_is_never_used_again() {
        let directory = tempfile::tempdir().unwrap();
        let open = || Store::open(directory.path(), Duration::from_secs(5)).unwrap();
        let add = "INSERT INTO memories (summary, created, written) VALUES ('fact', 1, 1)";
        let store = open();
        store
            .connection
            .lock()
            .unwrap()
            .execute_batch(&format!(
                "{add};
                 INSERT INTO projects VALUES ('forge');
                 INSERT INTO project_scopes VALUES (1, 'forge');
                 INSERT INTO confirmations (memory, at) VALUES (1, 2);
                 DELETE FROM memories;"
            ))
            .unwrap();
        drop(store);

        let store = open();
        let connection = store.connection.lock().unwrap();
        connection.execute(add, []).unwrap();
        assert_eq!(connection.last_insert_rowid(), 2);
        let left: u32 = connection
            .query_row(
                "SELECT (SELECT count(*) FROM project_scopes) + (SELECT count(*) FROM confirmations)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }
}
