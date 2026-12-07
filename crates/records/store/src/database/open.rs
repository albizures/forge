//! Creating and opening the database.
use super::{
    Location,
    checks::{self, APPLICATION_ID, unusable},
    migration,
};
use forge_records_app::RegistrationError;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::Path,
    time::Duration,
};

/// The schema this forge-records uses, stored as the database's `user_version`.
pub const SCHEMA: u32 = CURRENT.number();

// Schema 1 is not released until the cutover to forge-records. Until then, the tickets that
// reshape Projects, Workspaces and Checkouts change these files in place and add no migration;
// from the cutover on, every change is a new migration step.
/// The whole schema, one file per capability, in dependency order.
const TABLES: &[&str] = &[
    include_str!("../schema/workspaces.sql"),
    include_str!("../schema/projects.sql"),
    include_str!("../schema/records.sql"),
    include_str!("../schema/notes.sql"),
    include_str!("../schema/forced_completions.sql"),
];

const CURRENT: Schema = Schema {
    tables: TABLES,
    migrations: &[],
};

/// How long a write waits for another connection to finish its own.
const BUSY: Duration = Duration::from_secs(5);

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

/// Opens the database at `path`, creating it if it is missing and migrating it if it is older.
/// Any other is refused untouched.
pub(crate) fn open(path: &Path) -> Result<Connection, RegistrationError> {
    open_as(path, BUSY, &CURRENT)
}

/// A new database in memory, for tests and composition.
pub(crate) fn in_memory() -> rusqlite::Result<Connection> {
    let mut connection = Connection::open_in_memory()?;
    configure(&connection)?;
    fill(&mut connection, &CURRENT)?;
    Ok(connection)
}

pub(super) fn open_as(
    path: &Path,
    busy: Duration,
    schema: &Schema,
) -> Result<Connection, RegistrationError> {
    let at = Location::new(path);
    if !checks::exists(path)? {
        checks::nothing_remains(&at)?;
        create(&at, busy, schema)?;
    }
    checks::header(&at, schema.number())?;
    let mut connection = connect(path, busy).map_err(|error| unusable(&at, &error))?;
    let found = checks::contents(&at, &connection, schema.number())?;
    configure(&connection).map_err(|error| unusable(&at, &error))?;
    if found != schema.number() {
        migration::migrate(&mut connection, &at, found, schema)?;
    }
    Ok(connection)
}

/// Builds the database beside its place and moves it there whole, so that an interrupted
/// creation is not mistaken for a foreign database.
fn create(at: &Location, busy: Duration, schema: &Schema) -> Result<(), RegistrationError> {
    let unfinished = at.beside(".new");
    let failed = |error: &dyn std::error::Error| unusable(at, error);
    discard(&unfinished).map_err(|error| failed(&error))?;
    File::create_new(&unfinished).map_err(|error| failed(&error))?;
    build(&unfinished, busy, schema).map_err(|error| failed(&error))?;
    fs::rename(&unfinished, &at.path)
        .and_then(|()| File::open(at.directory())?.sync_all())
        .map_err(|error| failed(&error))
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
    fill(&mut connection, schema)?;
    connection.close().map_err(|(_, error)| error)
}

fn fill(connection: &mut Connection, schema: &Schema) -> rusqlite::Result<()> {
    let transaction = connection.transaction()?;
    for tables in schema.tables {
        transaction.execute_batch(tables)?;
    }
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.pragma_update(None, "user_version", schema.number())?;
    transaction.commit()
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
    connection.pragma_update(None, "foreign_keys", true)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    #[test]
    fn a_connection_is_durable_and_checks_references() {
        let directory = tempfile::tempdir().unwrap();
        let connection = super::open(&directory.path().join("records.sqlite3")).unwrap();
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
        let busy: u32 = connection
            .query_row("SELECT timeout FROM pragma_busy_timeout", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(Duration::from_millis(busy.into()), super::BUSY);
    }

    #[test]
    fn an_interrupted_creation_is_made_again() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("records.sqlite3");
        std::fs::write(directory.path().join("records.sqlite3.new"), "half").unwrap();
        std::fs::write(directory.path().join("records.sqlite3.new-journal"), "half").unwrap();
        drop(super::open(&path).unwrap());
        let mut names: Vec<_> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["records.sqlite3"]);
    }
}
