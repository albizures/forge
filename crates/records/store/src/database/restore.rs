//! Putting back the newest backup this forge-records can open, in place of a database from a
//! later one. The database it replaces is set aside and never deleted, and the backup stays.
//! Copied from forge-workspaces, which follows the broker's rules: Tools share no store code.
use super::{
    BACKUPS, Location,
    checks::{self, APPLICATION_ID, Header, INSTRUCTIONS, unusable},
    open::{self, SCHEMA},
};
use forge_records_app::RegistrationError;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind},
    os::unix::fs::DirBuilderExt,
    path::Path,
    time::Duration,
};

/// Where a database that a restore replaced is kept, beside it. It is never read, and never
/// counts as a backup or a journal.
pub const SET_ASIDE: &str = "set-aside";

/// Why a newer database could not be replaced: no backup this forge-records can open.
const NO_OPENABLE_BACKUP: &str = "no-openable-backup";

/// What a restore found, and did.
#[derive(Debug, PartialEq, Eq)]
pub enum Restored {
    /// There is no database to replace.
    NoDatabase,
    /// The database has this schema, which this forge-records can open, passes the checks of a
    /// live database, and was left as it is.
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

/// Restores the database at `path`, in a directory whose lock the caller holds. A failure puts
/// back whatever the restore had moved, or else says what to move back by hand.
///
/// # Errors
///
/// Refuses a database this forge-records would refuse to open with the same code, and a newer
/// one without an openable backup with `no-openable-backup`; fails with `storage` when a file
/// cannot be read or moved. The caller decides the exit: a restore never stops a supervisor.
pub fn restore(path: &Path) -> Result<Restored, RegistrationError> {
    restore_as(&Location::new(path), SCHEMA, &mut |from, to| {
        fs::rename(from, to)
    })
}

/// Renames a file: `fs::rename`, unless a test makes it fail.
type Rename<'a> = &'a mut dyn FnMut(&Path, &Path) -> io::Result<()>;

fn restore_as(
    at: &Location,
    newest: u32,
    rename: Rename<'_>,
) -> Result<Restored, RegistrationError> {
    let directory = at.directory();
    let name = at.name();
    if !checks::exists(&at.path)? {
        return Ok(Restored::NoDatabase);
    }
    let schema = checks::header_schema(at)?;
    if schema <= newest {
        checks::known(at, schema, newest)?;
        return Ok(Restored::Openable(contents(at, newest)?));
    }
    let Some(backup) = newest_backup(directory, newest)? else {
        return Err(RegistrationError::new(
            NO_OPENABLE_BACKUP,
            format!(
                "{name} has schema {schema}, and no backup in {BACKUPS}/ has schema {newest} or older and passes its checks. Nothing was changed. {INSTRUCTIONS}"
            ),
        ));
    };
    let backup = format!("{BACKUPS}/{backup}");
    // A copy that was not finished never looks like a database.
    let unfinished_name = format!("{name}.new");
    let unfinished = directory.join(&unfinished_name);
    open::discard(&unfinished).map_err(|error| cannot("remove an unfinished database", &error))?;
    let mut moves = Moves {
        directory,
        unfinished: &unfinished_name,
        rename,
        done: Vec::new(),
        made_folder: false,
    };
    let replaced = (|| {
        fs::copy(directory.join(&backup), &unfinished)
            .and_then(|_| File::open(&unfinished)?.sync_all())
            .map_err(|error| ("copy the backup", error))?;
        let set_aside = set_aside(&mut moves, &name, schema)?;
        moves
            .rename(&unfinished_name, &name)
            .and_then(|()| File::open(directory)?.sync_all())
            .map_err(|error| ("put the backup in place", error))?;
        Ok(set_aside)
    })();
    match replaced {
        Ok(set_aside) => Ok(Restored::Replaced {
            schema,
            backup,
            set_aside,
        }),
        Err(Stop::Failed(what, error)) => Err(moves.undo(what, &error)),
        Err(Stop::Before(failure)) => Err(moves.undo_before(failure)),
    }
}

/// Why a restore stopped after it began to change the directory.
enum Stop {
    /// A step failed.
    Failed(&'static str, io::Error),
    /// It stopped with this failure before it moved anything.
    Before(RegistrationError),
}

impl From<(&'static str, io::Error)> for Stop {
    fn from((what, error): (&'static str, io::Error)) -> Self {
        Self::Failed(what, error)
    }
}

/// What a restore has moved, by paths inside the directory, so that a failure can move it back.
struct Moves<'a> {
    directory: &'a Path,
    /// The name of the unfinished copy of the backup.
    unfinished: &'a str,
    rename: Rename<'a>,
    done: Vec<(String, String)>,
    /// Whether the restore made `set-aside/`.
    made_folder: bool,
}

impl Moves<'_> {
    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        (self.rename)(&self.directory.join(from), &self.directory.join(to))?;
        self.done.push((from.to_owned(), to.to_owned()));
        Ok(())
    }

    /// Moves everything back after a step failed, and removes the unfinished copy.
    fn undo(self, what: &str, error: &io::Error) -> RegistrationError {
        let failed = format!("the restore could not {what} ({error})");
        match self.put_back() {
            Ok(()) => RegistrationError::new("storage", format!("{failed}. Nothing was changed.")),
            Err(by_hand) => RegistrationError::new("storage", format!("{failed}, {by_hand}")),
        }
    }

    /// Tidies up after a failure that came before anything was moved.
    fn undo_before(self, failure: RegistrationError) -> RegistrationError {
        debug_assert!(self.done.is_empty());
        if let Err(by_hand) = self.put_back() {
            tracing::warn!(by_hand, "a failed restore could not tidy up after itself");
        }
        failure
    }

    /// Undoes the moves, newest first, then removes `set-aside/` if the restore made it and the
    /// unfinished copy. What could not be undone is returned as what to do by hand.
    fn put_back(mut self) -> Result<(), String> {
        let unfinished = self.directory.join(self.unfinished);
        while let Some((from, to)) = self.done.pop() {
            if let Err(error) = fs::rename(self.directory.join(&to), self.directory.join(&from)) {
                self.done.push((from, to));
                let by_hand: Vec<_> = self
                    .done
                    .iter()
                    .rev()
                    .map(|(from, to)| format!("{to} back to {from}"))
                    .collect();
                return Err(format!(
                    "and could not undo it ({error}). Move {} by hand, and then remove {}.",
                    by_hand.join(", then "),
                    self.unfinished
                ));
            }
        }
        let folder = self.directory.join(SET_ASIDE);
        let tidied = (|| {
            if self.made_folder {
                fs::remove_dir(&folder)?;
            }
            open::discard(&unfinished)?;
            File::open(self.directory)?.sync_all()
        })();
        if let Err(error) = tidied {
            // Everything is back where it was; only leftovers no forge-records reads may remain.
            tracing::warn!(%error, "a failed restore could not tidy up after itself");
        }
        Ok(())
    }
}

/// Runs a live database's checks on a copy of the database and its journal, so that `SQLite`
/// undoes an unfinished transaction in the copy and never in the database, and returns the
/// schema. The copy is removed.
fn contents(at: &Location, newest: u32) -> Result<u32, RegistrationError> {
    let copy = at.beside(".check");
    open::discard(&copy).map_err(|error| cannot("remove an unfinished check", &error))?;
    let checked = (|| {
        fs::copy(&at.path, &copy)
            .map_err(|error| cannot("copy the database to check it", &error))?;
        let mut journal = copy.clone().into_os_string();
        journal.push("-journal");
        match fs::copy(at.journal(), &journal) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(cannot("copy the database's journal to check it", &error));
            }
            _ => {}
        }
        let connection = open::connect(&copy, CHECKING).map_err(|error| unusable(at, &error))?;
        // Messages name the database, not its copy.
        checks::contents(at, &connection, newest)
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
fn newest_backup(directory: &Path, newest: u32) -> Result<Option<String>, RegistrationError> {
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
fn opens(backups: &Path, name: &str, schema: u32) -> Result<bool, RegistrationError> {
    let path = backups.join(name);
    let unreadable = |error: &dyn std::error::Error| {
        RegistrationError::new(
            "storage",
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
        Header::Schema(_) | Header::Not(..) => return Ok(false),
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
fn set_aside(moves: &mut Moves<'_>, database: &str, schema: u32) -> Result<String, Stop> {
    let folder = moves.directory.join(SET_ASIDE);
    match DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => moves.made_folder = true,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(("make the folder for set-aside databases", error).into()),
    }
    let time = Connection::open_in_memory()
        .and_then(|sqlite| {
            sqlite.query_row("SELECT strftime('%Y%m%dT%H%M%fZ', 'now')", [], |row| {
                row.get::<_, String>(0)
            })
        })
        .map_err(|error| ("read the time", io::Error::other(error)))?;
    let name = format!("{SET_ASIDE}/schema-{schema}-{time}.sqlite3");
    let journal = |name: &str| format!("{name}-journal");
    for taken in [name.clone(), journal(&name)] {
        if checks::exists(&moves.directory.join(&taken)).map_err(Stop::Before)? {
            return Err(Stop::Before(RegistrationError::new(
                "refused",
                format!("{taken} already exists. Nothing was changed."),
            )));
        }
    }
    // The database first: a journal left alone is refused, while a database without its journal
    // could be read as if its unfinished transaction had been made.
    let mut move_both = || {
        moves.rename(database, &name)?;
        match moves.rename(&journal(database), &journal(&name)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        File::open(&folder)?.sync_all()
    };
    move_both().map_err(|error| ("set the database aside", error))?;
    Ok(name)
}

fn cannot(what: &str, error: &io::Error) -> RegistrationError {
    RegistrationError::new(
        "storage",
        format!("the restore could not {what} ({error})."),
    )
}

#[cfg(test)]
mod tests {
    use super::{CHECKING, Location, Restored, SCHEMA, restore_as};
    use crate::database::{
        BACKUPS,
        migration::SCHEMA_1,
        open::{open, open_as},
    };
    use rusqlite::Connection;
    use std::{
        collections::BTreeMap,
        fs, io,
        path::{Path, PathBuf},
    };

    /// Every entry under `directory`, by its path inside it, with a file's contents.
    fn tree(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut found = BTreeMap::new();
        let mut pending = vec![directory.to_owned()];
        while let Some(next) = pending.pop() {
            for entry in fs::read_dir(&next).unwrap() {
                let path = entry.unwrap().path();
                let inside = path.strip_prefix(directory).unwrap().to_owned();
                if path.is_dir() {
                    pending.push(path);
                    found.insert(inside, Vec::new());
                } else {
                    found.insert(inside, fs::read(&path).unwrap());
                }
            }
        }
        found
    }

    #[test]
    fn a_restore_that_fails_halfway_puts_everything_back() {
        for failing in 1..=3 {
            let directory = tempfile::tempdir().unwrap();
            let directory = directory.path();
            let database = directory.join("records.sqlite3");
            drop(open(&database).unwrap());
            fs::create_dir(directory.join(BACKUPS)).unwrap();
            fs::copy(
                &database,
                directory
                    .join(BACKUPS)
                    .join(format!("schema-{SCHEMA}-20260101T000000.000Z.sqlite3")),
            )
            .unwrap();
            Connection::open(&database)
                .unwrap()
                .pragma_update(None, "user_version", SCHEMA + 1)
                .unwrap();
            fs::write(directory.join("records.sqlite3-journal"), "unfinished").unwrap();
            let before = tree(directory);
            let mut renames = 0;
            let mut rename = |from: &Path, to: &Path| {
                renames += 1;
                if renames == failing {
                    return Err(io::Error::other("injected"));
                }
                fs::rename(from, to)
            };

            let failure = restore_as(&Location::new(&database), SCHEMA, &mut rename).unwrap_err();

            assert_eq!(failure.code, "storage", "{failing}: {}", failure.message);
            assert!(
                failure
                    .message
                    .ends_with("(injected). Nothing was changed."),
                "{failing}: {}",
                failure.message
            );
            assert_eq!(tree(directory), before, "{failing}");
        }
    }

    /// A rollback across the first migration: the rules are the same in the release of schema 1,
    /// for which 1 is the newest schema.
    #[test]
    fn a_build_of_schema_1_goes_back_to_the_backup_the_migration_made() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("records.sqlite3");
        open_as(&path, CHECKING, &SCHEMA_1)
            .unwrap()
            .execute_batch(
                "INSERT INTO workspaces VALUES ('factory');
                 INSERT INTO projects VALUES ('factory', 'forge', NULL);",
            )
            .unwrap();
        open(&path)
            .unwrap()
            .execute("INSERT INTO projects VALUES ('later', NULL)", [])
            .unwrap();

        let restored = restore_as(&Location::new(&path), 1, &mut |from, to| {
            fs::rename(from, to)
        })
        .unwrap();

        // Changed by "How do existing Records and skills move to default@1?" (issue 09): schema 3
        // came after it, so the database set aside is of the current schema, not 2.
        let Restored::Replaced {
            schema: SCHEMA,
            backup,
            set_aside,
        } = restored
        else {
            panic!("{restored:?}");
        };
        assert!(backup.starts_with("backups/schema-1-"), "{backup}");
        assert!(directory.path().join(backup).is_file());
        let projects = |path: &Path, columns: &str| -> String {
            Connection::open(path)
                .unwrap()
                .query_row(
                    &format!("SELECT group_concat({columns}) FROM projects"),
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        drop(open_as(&path, CHECKING, &SCHEMA_1).unwrap());
        assert_eq!(
            projects(&path, "workspace_id || '/' || slug"),
            "factory/forge"
        );
        // What came after the migration is only in the database set aside.
        let set_aside = directory.path().join(set_aside);
        assert_eq!(projects(&set_aside, "id ORDER BY id"), "forge,later");
    }
}
