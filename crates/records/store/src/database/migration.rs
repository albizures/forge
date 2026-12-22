//! Moving an older database to this forge-records's schema: forward only, and never without a
//! checked backup. Backups are never deleted.
#[cfg(test)]
mod tests;
mod to_schema_2;
mod to_schema_3;
mod to_schema_4;

#[cfg(test)]
pub(super) use to_schema_2::SCHEMA_1;
pub(super) use to_schema_2::TO_SCHEMA_2;
pub(super) use to_schema_3::{TO_SCHEMA_3, insert_default_1};
pub(super) use to_schema_4::TO_SCHEMA_4;

use super::{
    BACKUPS, Location,
    checks::{self, APPLICATION_ID, MIGRATION_FAILED},
    open::{self, Schema},
};
use forge_records_app::RegistrationError;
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

/// What takes a database from one schema to the next. It runs in a transaction that also runs the
/// other steps, with references unchecked until its end, so that it can rebuild tables.
pub(super) struct Step {
    /// Refuses a database this step cannot move, and says why. It runs first, and only reads.
    pub(super) check: fn(&Connection) -> Result<(), Wrong>,
    pub(super) sql: &'static str,
    /// Writes what SQL alone cannot, after `sql`, in the same transaction.
    pub(super) then: fn(&Connection) -> Result<(), Wrong>,
}

/// Backs a database of an older schema up and migrates it.
pub(super) fn migrate(
    connection: &mut Connection,
    at: &Location,
    from: u32,
    schema: &Schema,
) -> Result<(), RegistrationError> {
    let to = schema.number();
    tracing::info!(from, to, "migrating");
    let failed = |wrong: &Wrong, backup: &str| {
        tracing::error!(from, to, reason = %wrong, "migration failed");
        RegistrationError::new(
            MIGRATION_FAILED,
            format!(
                "{} could not be moved from schema {from} to schema {to} ({wrong}). It was left unchanged{backup}. {}",
                at.name(),
                checks::INSTRUCTIONS
            ),
        )
    };
    let backup = back_up(connection, at.directory(), from).map_err(|wrong| failed(&wrong, ""))?;
    tracing::info!(backup, "backed up");
    apply(connection, from, schema)
        .map_err(|wrong| failed(&wrong, &format!(", and {BACKUPS}/{backup} is a copy of it")))?;
    tracing::info!(from, to, "migrated");
    Ok(())
}

/// Copies the database into the folder for backups, and returns the copy's file name.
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
            (step.check)(&transaction)?;
            transaction.execute_batch(step.sql)?;
            (step.then)(&transaction)?;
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
