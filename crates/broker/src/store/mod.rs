//! The database. Only the holder of the daemon's lock opens it, on one connection.
mod blocks;
mod calls;
mod checks;
mod conversations;
mod inbox;
mod issuers;
mod messages;
mod migration;
mod notices;
mod open;
mod participants;
mod reading;
mod registration;
mod registrations;
mod replying;
mod restore;
mod retiring;
mod sending;
mod waiting;

pub(crate) use issuers::Standing;
pub(crate) use open::SCHEMA;
pub(crate) use restore::{Restored, restore};

use crate::{
    failure::{Failure, Word},
    identity::Session,
    listeners::Listeners,
    waits::Waits,
};
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};
use std::sync::{Mutex, PoisonError};
use tokio::sync::watch;

/// What the daemon's memory knows of who is about to see a Message.
#[derive(Clone, Copy)]
pub(crate) struct Attending<'a> {
    pub(crate) waits: &'a Waits,
    pub(crate) listeners: &'a Listeners,
}

pub(crate) struct Store {
    connection: Mutex<Connection>,
    changed: watch::Sender<()>,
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
        let written = self
            .transaction(TransactionBehavior::Immediate, command)
            .map_err(|abort| failure(abort, "store this", " Nothing was accepted."))?;
        self.changed.send_replace(());
        Ok(written)
    }

    /// Runs a command of a Session. That it was given shows that the Session runs, even if it is
    /// refused and leaves nothing else.
    fn command<T>(
        &self,
        session: &Session,
        now: i64,
        command: impl FnOnce(&Transaction<'_>) -> Result<T, Abort>,
    ) -> Result<T, Failure> {
        let mut refused = false;
        let done = self.write(|transaction| {
            command(transaction).inspect_err(|abort| refused = matches!(abort, Abort::Failure(_)))
        });
        if refused {
            // The refusal is the answer whether or not this can be stored, which is logged.
            let _ = self.write(|transaction| Ok(participants::current(transaction, session, now)?));
        }
        done
    }

    /// Tells whenever a command has changed something, from now on.
    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// Runs a command that only reads, from one consistent state.
    fn read<T>(
        &self,
        command: impl FnOnce(&Transaction<'_>) -> Result<T, Abort>,
    ) -> Result<T, Failure> {
        self.transaction(TransactionBehavior::Deferred, command)
            .map_err(|abort| failure(abort, "read its database", ""))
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

fn no_randomness(error: getrandom::Error) -> Failure {
    Failure::new(
        Word::StorageError,
        format!("the daemon could not make an identifier ({error}). Nothing was accepted."),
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
    fn a_full_disk_fails_one_command_and_accepts_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path(), Duration::from_secs(5)).unwrap();
        let add = |id: &str, size: u32| {
            store.write(|transaction| {
                transaction.execute(
                    "INSERT INTO participants (id, name) VALUES (?1, 'small')",
                    [id],
                )?;
                transaction.execute(
                    "INSERT INTO participants (id, name) VALUES (?1 || 'l', hex(zeroblob(?2)))",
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
            "storage error: the daemon could not store this (disk full). Nothing was accepted."
        );
        // Not even the part of it that had room.
        add("b", 1).unwrap();
    }
}
