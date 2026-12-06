//! Putting back the newest backup this broker can open, in place of a database from a later
//! broker. The database it replaces is set aside and never deleted, and the backup stays.
use super::{
    checks::{self, APPLICATION_ID, Header},
    open::{self, SCHEMA},
};
use crate::{
    failure::{Failure, Word},
    paths::{BACKUPS, DATABASE},
};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind},
    os::unix::fs::DirBuilderExt,
    path::Path,
    time::Duration,
};

/// Where a database that a restore replaced is kept. It is never read, and never counts as a
/// backup or a journal.
pub(crate) const SET_ASIDE: &str = "set-aside";

/// What a restore found, and did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Restored {
    /// There is no database to replace.
    NoDatabase,
    /// The database has this schema, which this broker can open, passes the checks of a live
    /// database, and was left as it is.
    Openable(u32),
    /// The database, of a later schema, was set aside and a backup put in its place.
    Replaced {
        /// The database's schema.
        schema: u32,
        /// The backup's path inside the directory.
        backup: String,
        /// Where the database went, inside the directory.
        set_aside: String,
    },
}

/// Restores the directory, whose lock the caller holds. A failure changed nothing, and is never
/// one of the words that stop a supervisor.
pub(crate) fn restore(directory: &Path) -> Result<Restored, Failure> {
    restore_as(directory, SCHEMA).map_err(|failure| match failure.word {
        Word::StoreRefused | Word::MigrationFailed => Failure {
            word: Word::Refused,
            ..failure
        },
        _ => failure,
    })
}

fn restore_as(directory: &Path, newest: u32) -> Result<Restored, Failure> {
    let database = directory.join(DATABASE);
    if !checks::exists(&database)? {
        return Ok(Restored::NoDatabase);
    }
    let schema = checks::header_schema(&database)?;
    if schema <= newest {
        checks::known(schema, newest)?;
        return Ok(Restored::Openable(contents(directory, newest)?));
    }
    let Some(backup) = newest_backup(directory, newest)? else {
        return Err(Failure::refused(format!(
            "{DATABASE} has schema {schema}, and no backup in {BACKUPS}/ has schema {newest} or older and passes its checks. Nothing was changed."
        ))
        .next(checks::INSTRUCTIONS));
    };
    let backup = format!("{BACKUPS}/{backup}");
    // A copy that was not finished never looks like a database.
    let unfinished = directory.join(format!("{DATABASE}.new"));
    open::discard(&unfinished).map_err(|error| cannot("remove an unfinished database", &error))?;
    fs::copy(directory.join(&backup), &unfinished)
        .and_then(|_| File::open(&unfinished)?.sync_all())
        .map_err(|error| cannot("copy the backup", &error))?;
    let set_aside = set_aside(directory, schema)?;
    fs::rename(&unfinished, &database)
        .and_then(|()| File::open(directory)?.sync_all())
        .map_err(|error| cannot("put the backup in place", &error))?;
    Ok(Restored::Replaced {
        schema,
        backup,
        set_aside,
    })
}

/// Runs a live database's checks on a copy of the database and its journal, so that `SQLite`
/// undoes an unfinished transaction in the copy and never in the database, and returns the
/// schema. The copy is removed.
fn contents(directory: &Path, newest: u32) -> Result<u32, Failure> {
    let copy = directory.join(format!("{DATABASE}.check"));
    open::discard(&copy).map_err(|error| cannot("remove an unfinished check", &error))?;
    let checked = (|| {
        fs::copy(directory.join(DATABASE), &copy)
            .map_err(|error| cannot("copy the database to check it", &error))?;
        let mut journal = copy.clone().into_os_string();
        journal.push("-journal");
        match fs::copy(directory.join(format!("{DATABASE}-journal")), &journal) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(cannot("copy the database's journal to check it", &error));
            }
            _ => {}
        }
        let connection =
            open::connect(&copy, CHECKING).map_err(|error| checks::unusable(&error))?;
        checks::contents(&connection, newest)
    })();
    if let Err(error) = open::discard(&copy) {
        tracing::warn!(%error, "the copy of a checked database could not be removed");
    }
    checked
}

/// How long checking a copy waits for a lock, which nobody else takes.
const CHECKING: Duration = Duration::from_secs(5);

/// The name in `backups/` of the newest backup with a schema from 1 to `newest` that passes the
/// checks of a database, if there is one.
fn newest_backup(directory: &Path, newest: u32) -> Result<Option<String>, Failure> {
    let backups = directory.join(BACKUPS);
    let entries = match fs::read_dir(&backups) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cannot("read its backups", &error)),
    };
    let mut candidates = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| cannot("read its backups", &error))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Some((schema, time)) = backup_name(&name)
            && (1..=newest).contains(&schema)
        {
            candidates.push((time.to_owned(), schema, name));
        }
    }
    // The time in the name has a fixed width, so its text sorts as the time does.
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    for (_, schema, name) in candidates {
        if opens(&backups, &name, schema)? {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// The schema and time in a backup's name, `schema-<n>-<time>.sqlite3`.
fn backup_name(name: &str) -> Option<(u32, &str)> {
    let (schema, time) = name
        .strip_prefix("schema-")?
        .strip_suffix(".sqlite3")?
        .split_once('-')?;
    let schema = schema.parse().ok()?;
    (!time.is_empty()).then_some((schema, time))
}

/// Whether a backup passes the checks of a live database and has the schema its name says. It is
/// only read. A backup that could not be read is an error, not one that fails the checks.
fn opens(backups: &Path, name: &str, schema: u32) -> Result<bool, Failure> {
    let path = backups.join(name);
    let unreadable = |error: &dyn std::error::Error| {
        Failure::new(
            Word::StorageError,
            format!("the restore could not read the backup {BACKUPS}/{name} ({error})."),
        )
    };
    match fs::symlink_metadata(&path) {
        Ok(found) if found.is_file() => {}
        Ok(_) => return Ok(false),
        Err(error) => return Err(unreadable(&error)),
    }
    match checks::read_header(&path).map_err(|error| unreadable(&error))? {
        Header::Schema(found) if found == schema => {}
        Header::Schema(_) | Header::Not(_) => return Ok(false),
    }
    let sound = || -> rusqlite::Result<bool> {
        let connection = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Ok(checks::is_sound(&connection, "integrity_check")?
            && checks::pragma(&connection, "application_id")? == APPLICATION_ID
            && checks::pragma(&connection, "user_version")? == schema)
    };
    match sound() {
        Ok(sound) => Ok(sound),
        Err(error)
            if matches!(
                error.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(unreadable(&error)),
    }
}

/// Moves the database, and then its journal if it has one, into `set-aside/`, named by the time
/// and its schema, and returns its new path inside the directory.
fn set_aside(directory: &Path, schema: u32) -> Result<String, Failure> {
    let folder = directory.join(SET_ASIDE);
    match DirBuilder::new().mode(0o700).create(&folder) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
            return Err(cannot("make the folder for set-aside databases", &error));
        }
        _ => {}
    }
    let time = Connection::open_in_memory()
        .and_then(|sqlite| {
            sqlite.query_row("SELECT strftime('%Y%m%dT%H%M%fZ', 'now')", [], |row| {
                row.get::<_, String>(0)
            })
        })
        .map_err(|error| cannot("read the time", &io::Error::other(error)))?;
    let name = format!("schema-{schema}-{time}.sqlite3");
    let journal = |name: &str| format!("{name}-journal");
    for taken in [folder.join(&name), folder.join(journal(&name))] {
        if checks::exists(&taken)? {
            return Err(Failure::refused(format!(
                "{SET_ASIDE}/{} already exists. Nothing was changed.",
                taken.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
    }
    // The database first: a journal left alone is refused, while a database without its journal
    // could be read as if its unfinished transaction had been made.
    let moved = || {
        fs::rename(directory.join(DATABASE), folder.join(&name))?;
        match fs::rename(
            directory.join(journal(DATABASE)),
            folder.join(journal(&name)),
        ) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        File::open(&folder)?.sync_all()
    };
    moved().map_err(|error| cannot("set the database aside", &error))?;
    Ok(format!("{SET_ASIDE}/{name}"))
}

fn cannot(what: &str, error: &io::Error) -> Failure {
    Failure::new(
        Word::StorageError,
        format!("the restore could not {what} ({error})."),
    )
}
