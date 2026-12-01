//! Creating and opening the database.
use super::Store;
use crate::{
    failure::{Failure, Word},
    paths::DATABASE,
};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::Path,
    sync::Mutex,
    time::Duration,
};

/// The schema this broker uses, stored as the database's `user_version`.
pub(crate) const SCHEMA: u32 = 1;

/// Marks a database as a broker's: `BRKR`.
const APPLICATION_ID: u32 = 0x4252_4b52;

/// The whole schema, one file per capability, in dependency order.
const TABLES: &[&str] = &[
    include_str!("schema/agents.sql"),
    include_str!("schema/messages.sql"),
];

impl Store {
    /// Opens the database in a directory whose lock the caller holds, creating it if it is
    /// missing. One that is not this broker's own schema is refused untouched.
    pub(crate) fn open(directory: &Path, busy: Duration) -> Result<Self, Failure> {
        let path = directory.join(DATABASE);
        if !path.try_exists().map_err(|error| unusable(&error))? {
            create(directory, &path, busy)?;
        }
        check_header(&path)?;
        let connection = connect(&path, busy).map_err(|error| unusable(&error))?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }
}

/// Builds the database beside its place and moves it there whole, so that an interrupted
/// creation is not mistaken for a foreign database.
fn create(directory: &Path, path: &Path, busy: Duration) -> Result<(), Failure> {
    let unfinished = directory.join(format!("{DATABASE}.new"));
    let journal = directory.join(format!("{DATABASE}.new-journal"));
    for leftover in [&unfinished, &journal] {
        match fs::remove_file(leftover) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(unusable(&error)),
            _ => {}
        }
    }
    File::create_new(&unfinished).map_err(|error| unusable(&error))?;
    build(&unfinished, busy).map_err(|error| unusable(&error))?;
    fs::rename(&unfinished, path)
        .and_then(|()| File::open(directory)?.sync_all())
        .map_err(|error| unusable(&error))
}

fn build(path: &Path, busy: Duration) -> rusqlite::Result<()> {
    let mut connection = connect(path, busy)?;
    let transaction = connection.transaction()?;
    for tables in TABLES {
        transaction.execute_batch(tables)?;
    }
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.pragma_update(None, "user_version", SCHEMA)?;
    transaction.commit()?;
    connection.close().map_err(|(_, error)| error)
}

fn connect(path: &Path, busy: Duration) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(busy)?;
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(connection)
}

/// Reads the file's header without `SQLite`, which may write to a database by opening it.
fn check_header(path: &Path) -> Result<(), Failure> {
    let refused = |what: String| {
        Err(Failure::refused(format!(
            "{DATABASE} {what}. It was left untouched."
        )))
    };
    let mut header = [0_u8; 100];
    match File::open(path).and_then(|mut file| file.read_exact(&mut header)) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => {
            return refused("is not a database".to_owned());
        }
        result => result.map_err(|error| unusable(&error))?,
    }
    let number = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    if !header.starts_with(b"SQLite format 3\0") {
        return refused("is not a database".to_owned());
    }
    if number(68) != APPLICATION_ID {
        return refused("is not a broker database".to_owned());
    }
    match number(60) {
        SCHEMA => Ok(()),
        other => refused(format!(
            "has schema {other}, and this broker uses schema {SCHEMA}"
        )),
    }
}

fn unusable(error: &dyn std::error::Error) -> Failure {
    Failure::new(
        Word::StorageError,
        format!("{DATABASE} cannot be opened ({error})."),
    )
}

#[cfg(test)]
mod tests {
    use super::Store;
    use std::time::Duration;

    #[test]
    fn a_connection_is_durable_and_checks_references() {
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
        let busy: u32 = connection
            .query_row("SELECT timeout FROM pragma_busy_timeout", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(busy, 5000);
    }
}
