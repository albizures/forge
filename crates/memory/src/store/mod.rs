//! The database. Only the holder of the daemon's lock opens it, on one connection, and holds it
//! for the daemon's whole run.
mod checks;
mod memories;
mod migration;
mod open;
mod projects;
mod restore;

pub(crate) use open::SCHEMA;
pub(crate) use restore::{Restored, restore};

use crate::failure::{Failure, Word};
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};
use std::sync::{Mutex, PoisonError};

pub(crate) struct Store {
    connection: Mutex<Connection>,
}

/// Why a transaction stops. None of its effects remain.
#[derive(Debug)]
pub(crate) enum Abort {
    /// A rule refused it.
    Failure(Failure),
    /// The database failed.
    Sqlite(rusqlite::Error),
}

impl From<Failure> for Abort {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

impl From<rusqlite::Error> for Abort {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

impl Store {
    /// Runs a command that may change something, and returns once it is committed.
    fn write<T>(
        &self,
        command: impl FnOnce(&Transaction<'_>) -> Result<T, Abort>,
    ) -> Result<T, Failure> {
        self.transaction(TransactionBehavior::Immediate, command)
            .map_err(|abort| failure(abort, "store this", " Nothing was changed."))
    }

    /// Runs a command that only reads, from one consistent state.
    fn read<T>(
        &self,
        command: impl FnOnce(&Transaction<'_>) -> Result<T, Abort>,
    ) -> Result<T, Failure> {
        self.transaction(TransactionBehavior::Deferred, command)
            .map_err(|abort| failure(abort, "read its database", ""))
    }

    /// Rewrites the whole database, so that text a transaction removed or replaced is nowhere in its
    /// file. `secure_delete` overwrites what is deleted, but not the copies that SQLite left when it
    /// moved rows between pages before.
    ///
    /// The transaction is committed, so a failure here is logged and does not fail the command. The
    /// next removal or edit of text rewrites the database again.
    fn erase_remains(&self) {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = connection.execute_batch("VACUUM") {
            tracing::error!(%error, "removed text may remain in the database file");
        }
    }

    fn transaction<T>(
        &self,
        behavior: TransactionBehavior,
        command: impl FnOnce(&Transaction<'_>) -> Result<T, Abort>,
    ) -> Result<T, Abort> {
        // A panic inside a transaction has already rolled it back.
        let mut connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let transaction = connection.transaction_with_behavior(behavior)?;
        let result = command(&transaction)?;
        transaction.commit()?;
        Ok(result)
    }
}

fn is_locked(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

fn failure(abort: Abort, doing: &str, consequence: &str) -> Failure {
    match abort {
        Abort::Failure(failure) => failure,
        Abort::Sqlite(error) => {
            let reason = match error.sqlite_error_code() {
                Some(ErrorCode::DiskFull) => "disk full".to_owned(),
                _ if is_locked(&error) => "the database is locked".to_owned(),
                _ => error.to_string(),
            };
            tracing::error!(%reason, "storage error");
            Failure::new(
                Word::StorageError,
                format!("the daemon could not {doing} ({reason}).{consequence}"),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Store;
    use std::time::Duration;

    #[test]
    fn a_full_disk_fails_one_command_and_changes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path(), Duration::from_secs(5)).unwrap();
        let add = |id: &str, size: u32| {
            store.write(|transaction| {
                transaction.execute("INSERT INTO projects (id) VALUES (?1)", [id])?;
                transaction.execute(
                    "CREATE TABLE fill AS SELECT ?1 AS id, zeroblob(?2) AS bytes",
                    (id, size),
                )?;
                Ok(())
            })
        };
        // What SQLite says of a full disk, it also says of a database that may not grow.
        store
            .connection
            .lock()
            .unwrap()
            .pragma_update(None, "max_page_count", 100)
            .unwrap();
        assert_eq!(
            add("a", 1_000_000).unwrap_err().to_string(),
            "storage-error: the daemon could not store this (disk full). Nothing was changed."
        );
        // Not even the part of it that had room.
        add("b", 1).unwrap();
    }
}
