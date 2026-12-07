//! Deciding whether a file is a database this forge-workspaces may use.
use crate::{
    failure::{Failure, Word},
    paths::{BACKUPS, DATABASE},
};
use rusqlite::{Connection, ErrorCode};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::Path,
};

/// Marks a database as a workspaces database: `WKSP`.
pub(super) const APPLICATION_ID: u32 = 0x574b_5350;

/// Refuses to take a missing database for one that never was.
pub(super) fn nothing_remains(directory: &Path) -> Result<(), Failure> {
    let missing = |what: &str| {
        Err(Failure::new(
            Word::StoreRefused,
            format!("{DATABASE} is missing, but {what}."),
        )
        .hint(INSTRUCTIONS))
    };
    // `SQLite` would undo it in the new database.
    if exists(&directory.join(format!("{DATABASE}-journal")))? {
        return missing("the journal of its unfinished transaction exists");
    }
    match fs::read_dir(directory.join(BACKUPS)).map(|mut backups| backups.next().is_some()) {
        Ok(true) => missing("backups exist"),
        Ok(false) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(unusable(&error)),
    }
}

/// Whether anything has this path. A link to nothing does: what it names may come back.
pub(super) fn exists(path: &Path) -> Result<bool, Failure> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(unusable(&error)),
    }
}

/// Reads the file's header without `SQLite`, which may write to a database by opening it, and
/// refuses one that is not a workspaces database or that this forge-workspaces does not know.
pub(super) fn header(path: &Path, newest: u32) -> Result<(), Failure> {
    known(header_schema(path)?, newest)
}

/// Reads the file's header as [`header`] does, and returns the schema it names, whatever it is.
pub(super) fn header_schema(path: &Path) -> Result<u32, Failure> {
    match read_header(path).map_err(|error| unusable(&error))? {
        Header::Schema(schema) => Ok(schema),
        Header::Not(what) => Err(refused(what)),
    }
}

/// What a file's header says.
pub(super) enum Header {
    /// It is a workspaces database of this schema, whatever the schema is.
    Schema(u32),
    /// It is not a database forge-workspaces could use, for this reason.
    Not(&'static str),
}

/// Reads the file's header without `SQLite`. Only a file that could not be read is an error.
pub(super) fn read_header(path: &Path) -> io::Result<Header> {
    let mut header = [0_u8; 100];
    match File::open(path).and_then(|mut file| file.read_exact(&mut header)) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => {
            return Ok(Header::Not("is not a database"));
        }
        result => result?,
    }
    let number = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    if !header.starts_with(b"SQLite format 3\0") {
        return Ok(Header::Not("is not a database"));
    }
    if number(68) != APPLICATION_ID {
        return Ok(Header::Not("is not a workspaces database"));
    }
    // What the header says would not be the whole truth.
    if header[18..20] != [1, 1] {
        return Ok(Header::Not(
            "has a write-ahead log, which a workspaces database never has",
        ));
    }
    Ok(Header::Schema(number(60)))
}

/// Checks what `SQLite` reads, and returns the schema. It agrees with the header unless `SQLite`
/// had to undo a transaction that a crash interrupted.
pub(super) fn contents(connection: &Connection, newest: u32) -> Result<u32, Failure> {
    let damaged = || refused("is damaged");
    let read = |error: rusqlite::Error| match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => damaged(),
        _ => unusable(&error),
    };
    if !is_sound(connection, "quick_check").map_err(read)? {
        return Err(damaged());
    }
    if pragma(connection, "application_id").map_err(read)? != APPLICATION_ID {
        return Err(refused("is not a workspaces database"));
    }
    let schema = pragma(connection, "user_version").map_err(read)?;
    known(schema, newest)?;
    Ok(schema)
}

/// Runs `quick_check` or `integrity_check`.
pub(super) fn is_sound(connection: &Connection, check: &str) -> rusqlite::Result<bool> {
    let result: String =
        connection.query_row(&format!("PRAGMA {check}(1)"), [], |row| row.get(0))?;
    Ok(result == "ok")
}

/// Reads a number as the header stores it, which `SQLite` takes to be signed.
pub(super) fn pragma(connection: &Connection, name: &str) -> rusqlite::Result<u32> {
    connection
        .pragma_query_value(None, name, |row| row.get(0))
        .map(i32::cast_unsigned)
}

pub(super) fn known(schema: u32, newest: u32) -> Result<(), Failure> {
    if (1..=newest).contains(&schema) {
        return Ok(());
    }
    Err(refused(&format!(
        "has schema {schema}, and this forge-workspaces uses schema {newest}"
    )))
}

fn refused(what: &str) -> Failure {
    Failure::new(
        Word::StoreRefused,
        format!("{DATABASE} {what}. It was left untouched."),
    )
    .hint(INSTRUCTIONS)
}

/// Where the Operator learns what to do about a database that cannot be used.
pub(super) const INSTRUCTIONS: &str =
    "see Restore a backup in crates/workspaces/README.md of the Forge repository.";

pub(super) fn unusable(error: &dyn std::error::Error) -> Failure {
    Failure::new(
        Word::StorageError,
        format!("{DATABASE} cannot be opened ({error})."),
    )
}
