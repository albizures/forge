//! Deciding whether a file is a database this forge-records may use. Each kind of refused store
//! has its own error code; all of them need the Operator.
use super::{BACKUPS, Location};
use forge_records_app::RegistrationError;
use rusqlite::{Connection, ErrorCode};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::Path,
};

/// Marks a database as a records database: `RCDS`. The old forge's `FORG` is not one.
pub(super) const APPLICATION_ID: u32 = 0x5243_4453;

/// A file that is not an `SQLite` database.
pub const NOT_A_DATABASE: &str = "store-not-a-database";
/// An `SQLite` database that is not a records database, such as an old `forge.db`.
pub const NOT_RECORDS: &str = "store-not-records";
/// A records database in write-ahead-log mode, which records never uses.
pub const WRITE_AHEAD_LOG: &str = "store-write-ahead-log";
/// A records database of a schema this forge-records does not know, such as a newer one.
pub const UNKNOWN_SCHEMA: &str = "store-unknown-schema";
/// A records database that fails its check.
pub const DAMAGED: &str = "store-damaged";
/// No database, but the journal of one or backups remain.
pub const MISSING: &str = "store-missing";
/// A migration that failed and was undone.
pub const MIGRATION_FAILED: &str = "migration-failed";

/// The error codes of a store that is refused untouched.
pub const REFUSED: [&str; 6] = [
    NOT_A_DATABASE,
    NOT_RECORDS,
    WRITE_AHEAD_LOG,
    UNKNOWN_SCHEMA,
    DAMAGED,
    MISSING,
];

/// Whether opening the store failed in a way that no restart can fix: a refused store or a
/// failed migration.
#[must_use]
pub fn needs_operator(error: &RegistrationError) -> bool {
    error.code == MIGRATION_FAILED || REFUSED.contains(&error.code)
}

/// Refuses to take a missing database for one that never was.
pub(super) fn nothing_remains(at: &Location) -> Result<(), RegistrationError> {
    let missing = |what: &str| {
        Err(RegistrationError::new(
            MISSING,
            format!("{} is missing, but {what}. {INSTRUCTIONS}", at.name()),
        ))
    };
    // `SQLite` would undo it in the new database.
    if exists(&at.journal())? {
        return missing("the journal of its unfinished transaction exists");
    }
    match fs::read_dir(at.directory().join(BACKUPS)).map(|mut backups| backups.next().is_some()) {
        Ok(true) => missing("backups exist"),
        Ok(false) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(unusable(at, &error)),
    }
}

/// Whether anything has this path. A link to nothing does: what it names may come back.
pub(super) fn exists(path: &Path) -> Result<bool, RegistrationError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(RegistrationError::new(
            "storage",
            format!("{} cannot be opened ({error}).", path.display()),
        )),
    }
}

/// Reads the file's header without `SQLite`, which may write to a database by opening it, and
/// refuses one that is not a records database or that this forge-records does not know.
pub(super) fn header(at: &Location, newest: u32) -> Result<(), RegistrationError> {
    known(at, header_schema(at)?, newest)
}

/// Reads the file's header as [`header`] does, and returns the schema it names, whatever it is.
pub(super) fn header_schema(at: &Location) -> Result<u32, RegistrationError> {
    match read_header(&at.path).map_err(|error| unusable(at, &error))? {
        Header::Schema(schema) => Ok(schema),
        Header::Not(code, what) => Err(refused(at, code, what)),
    }
}

/// What a file's header says.
pub(super) enum Header {
    /// It is a records database of this schema, whatever the schema is.
    Schema(u32),
    /// It is not a database forge-records could use: the error code, and why.
    Not(&'static str, &'static str),
}

/// Reads the file's header without `SQLite`. Only a file that could not be read is an error.
pub(super) fn read_header(path: &Path) -> io::Result<Header> {
    let not_a_database = Header::Not(NOT_A_DATABASE, "is not a database");
    let mut header = [0_u8; 100];
    match File::open(path).and_then(|mut file| file.read_exact(&mut header)) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(not_a_database),
        result => result?,
    }
    let number = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    if !header.starts_with(b"SQLite format 3\0") {
        return Ok(not_a_database);
    }
    if number(68) != APPLICATION_ID {
        return Ok(Header::Not(NOT_RECORDS, "is not a records database"));
    }
    // What the header says would not be the whole truth.
    if header[18..20] != [1, 1] {
        return Ok(Header::Not(
            WRITE_AHEAD_LOG,
            "has a write-ahead log, which a records database never has",
        ));
    }
    Ok(Header::Schema(number(60)))
}

/// Checks what `SQLite` reads, and returns the schema. It agrees with the header unless `SQLite`
/// had to undo a transaction that a crash interrupted.
pub(super) fn contents(
    at: &Location,
    connection: &Connection,
    newest: u32,
) -> Result<u32, RegistrationError> {
    let damaged = || refused(at, DAMAGED, "is damaged");
    let read = |error: rusqlite::Error| match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => damaged(),
        _ => unusable(at, &error),
    };
    if !is_sound(connection, "quick_check").map_err(read)? {
        return Err(damaged());
    }
    if pragma(connection, "application_id").map_err(read)? != APPLICATION_ID {
        return Err(refused(at, NOT_RECORDS, "is not a records database"));
    }
    let schema = pragma(connection, "user_version").map_err(read)?;
    known(at, schema, newest)?;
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

pub(super) fn known(at: &Location, schema: u32, newest: u32) -> Result<(), RegistrationError> {
    if (1..=newest).contains(&schema) {
        return Ok(());
    }
    Err(refused(
        at,
        UNKNOWN_SCHEMA,
        &format!("has schema {schema}, and this forge-records uses schema {newest}"),
    ))
}

fn refused(at: &Location, code: &'static str, what: &str) -> RegistrationError {
    RegistrationError::new(
        code,
        format!(
            "{} {what}. It was left untouched. {INSTRUCTIONS}",
            at.name()
        ),
    )
}

/// Where the Operator learns what to do about a database that cannot be used.
pub(super) const INSTRUCTIONS: &str =
    "See Restore a backup in crates/records/README.md of the Forge repository.";

pub(super) fn unusable(at: &Location, error: &dyn std::error::Error) -> RegistrationError {
    RegistrationError::new(
        "storage",
        format!("{} cannot be opened ({error}).", at.name()),
    )
}
