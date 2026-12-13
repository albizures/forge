//! Moving an older database to this forge-memory's schema: forward only, and never without a checked
//! backup. Backups are never deleted.
#[cfg(test)]
mod tests;

use super::{
    checks::{self, APPLICATION_ID},
    open::{self, Schema},
};
use crate::{
    failure::{Failure, Word},
    paths::{BACKUPS, DATABASE},
};
use rusqlite::{
    Connection,
    backup::{Backup, StepResult},
};
use std::{
    fs::{self, DirBuilder, File},
    io::ErrorKind,
    os::unix::fs::DirBuilderExt,
    path::Path,
};

/// What goes wrong in a migration.
type Wrong = Box<dyn std::error::Error>;

/// Backs a database of an older schema up and migrates it.
pub(super) fn migrate(
    connection: &mut Connection,
    directory: &Path,
    from: u32,
    schema: &Schema,
) -> Result<(), Failure> {
    let to = schema.number();
    tracing::info!(from, to, "migrating");
    let failed = |wrong: &Wrong, backup: &str| {
        tracing::error!(from, to, reason = %wrong, "migration failed");
        checks::for_the_operator(
            Word::MigrationFailed,
            &format!(
                "{DATABASE} could not be moved from schema {from} to schema {to} ({wrong}). It was left unchanged{backup}."
            ),
            // The previous build still runs on the unchanged database.
            "forgeup rollback memory",
        )
    };
    let backup = back_up(connection, directory, from).map_err(|wrong| failed(&wrong, ""))?;
    tracing::info!(backup, "backed up");
    apply(connection, from, schema)
        .map_err(|wrong| failed(&wrong, &format!(", and {BACKUPS}/{backup} is a copy of it")))?;
    tracing::info!(from, to, "migrated");
    Ok(())
}

/// Copies the database into the directory for backups, and returns the copy's file name.
fn back_up(connection: &Connection, directory: &Path, schema: u32) -> Result<String, Wrong> {
    let backups = directory.join(BACKUPS);
    match DirBuilder::new().mode(0o700).create(&backups) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
        _ => {}
    }
    let time: String =
        connection.query_row("SELECT strftime('%Y%m%dT%H%M%fZ', 'now')", [], |row| {
            row.get(0)
        })?;
    let name = format!("schema-{schema}-{time}.sqlite3");
    let backup = backups.join(&name);
    if backup.try_exists()? {
        return Err(format!("{BACKUPS}/{name} already exists").into());
    }
    // A copy that was not finished or not checked never looks like a backup.
    let unfinished = backups.join("unfinished");
    open::discard(&unfinished)?;
    if let Err(wrong) = copy(connection, &unfinished, schema) {
        if let Err(error) = open::discard(&unfinished) {
            tracing::warn!(%error, "an unfinished backup could not be removed");
        }
        return Err(wrong);
    }
    fs::rename(&unfinished, &backup)?;
    File::open(&backups)?.sync_all()?;
    File::open(directory)?.sync_all()?;
    Ok(name)
}

fn copy(connection: &Connection, to: &Path, schema: u32) -> Result<(), Wrong> {
    let mut copy = Connection::open(to)?;
    match Backup::new(connection, &mut copy)?.step(-1)? {
        StepResult::Done => {}
        other => return Err(format!("the backup was not finished: {other:?}").into()),
    }
    if !checks::is_sound(&copy, "integrity_check")?
        || checks::pragma(&copy, "application_id")? != APPLICATION_ID
        || checks::pragma(&copy, "user_version")? != schema
    {
        return Err("the backup is not sound".into());
    }
    copy.close().map_err(|(_, error)| error)?;
    Ok(())
}

fn apply(connection: &mut Connection, from: u32, schema: &Schema) -> Result<(), Wrong> {
    // Cannot be changed inside a transaction.
    connection.pragma_update(None, "foreign_keys", false)?;
    let transaction = connection.transaction()?;
    for (number, step) in (1..).zip(schema.migrations) {
        if number >= from {
            transaction.execute_batch(step)?;
        }
    }
    transaction.pragma_update(None, "user_version", schema.number())?;
    if !checks::is_sound(&transaction, "integrity_check")? {
        return Err("the result fails the integrity check".into());
    }
    if transaction
        .prepare("PRAGMA foreign_key_check")?
        .exists([])?
    {
        return Err("the result has references to nothing".into());
    }
    transaction.commit()?;
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(())
}
