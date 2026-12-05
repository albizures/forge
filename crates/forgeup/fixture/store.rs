//! The toy store: the file `store` in the data directory holds the store's schema as text.
//!
//! A build opens a store of its own schema. It creates a missing store, migrates an older one
//! after backing it up, and refuses a newer or damaged one. Backups are `backups/<n>`, each a
//! copy of a store; the highest `<n>` is the newest. Restore sets a newer store aside as
//! `set-aside/store-<schema>-<n>`, which is never deleted.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::trailer::Build;

/// Why the store could not be opened.
#[derive(Debug)]
pub enum OpenError {
    /// The store is refused, or its migration failed: restarting cannot help.
    NeedsOperator(String),
    /// Reading or writing the directory failed.
    Io(io::Error),
}

impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// How a restore ended without an I/O error.
#[derive(Debug)]
pub enum Outcome {
    /// Nothing needed restoring; nothing was renamed or removed.
    NoOp(String),
    /// A backup was put in place of a newer store.
    Restored(String),
    /// The store is newer and no backup this build can open exists; nothing changed.
    NoBackup(String),
}

/// The data directory of the fixture, which the caller holds the lock of.
pub struct Store<'a> {
    dir: &'a Path,
}

impl<'a> Store<'a> {
    pub fn new(dir: &'a Path) -> Self {
        Self { dir }
    }

    fn path(&self) -> PathBuf {
        self.dir.join("store")
    }

    fn backups_dir(&self) -> PathBuf {
        self.dir.join("backups")
    }

    /// Opens the store for `build`, creating or migrating it as needed.
    pub fn open(&self, build: &Build) -> Result<(), OpenError> {
        let Some(schema) = self.schema()? else {
            if !self.backups()?.is_empty() {
                return Err(OpenError::NeedsOperator(
                    "the store is missing but backups are present; restore one by hand".to_owned(),
                ));
            }
            return Ok(self.write_store(build.schema)?);
        };
        let schema = schema.map_err(OpenError::NeedsOperator)?;
        if schema > build.schema {
            return Err(OpenError::NeedsOperator(format!(
                "the store has schema {schema}, newer than this build's {}",
                build.schema
            )));
        }
        if schema < build.schema {
            let number = self.backups()?.last().map_or(1, |(number, _)| number + 1);
            fs::create_dir_all(self.backups_dir())?;
            copy_atomically(&self.path(), &self.backups_dir().join(number.to_string()))?;
            if build.fail_migration {
                return Err(OpenError::NeedsOperator(format!(
                    "the migration from schema {schema} to {} failed; backup {number} holds the store",
                    build.schema
                )));
            }
            self.write_store(build.schema)?;
        }
        Ok(())
    }

    /// Puts the newest backup this build can open in place of a newer store.
    pub fn restore(&self, build: &Build) -> io::Result<Outcome> {
        let Some(schema) = self.schema()? else {
            return Ok(Outcome::NoOp(
                "nothing to restore: there is no store".to_owned(),
            ));
        };
        let schema = match schema {
            Ok(schema) => schema,
            Err(damaged) => return Ok(Outcome::NoBackup(damaged)),
        };
        if schema <= build.schema {
            return Ok(Outcome::NoOp(format!(
                "nothing to restore: this build opens the store's schema {schema}"
            )));
        }
        let newest = self
            .backups()?
            .into_iter()
            .rfind(|(_, backup)| matches!(backup, Ok(backup) if *backup <= build.schema));
        let Some((number, _)) = newest else {
            return Ok(Outcome::NoBackup(format!(
                "no backup this build can open: the store has schema {schema}, newer than this build's {}",
                build.schema
            )));
        };
        let set_aside_dir = self.dir.join("set-aside");
        fs::create_dir_all(&set_aside_dir)?;
        let set_aside = (1..=u64::MAX)
            .map(|n| set_aside_dir.join(format!("store-{schema}-{n}")))
            .find(|path| !path.exists())
            .expect("an unused set-aside name");
        fs::rename(self.path(), &set_aside)?;
        copy_atomically(&self.backups_dir().join(number.to_string()), &self.path())?;
        Ok(Outcome::Restored(format!(
            "restored backup {number}; the newer store is set aside as {}",
            set_aside.display()
        )))
    }

    /// The store's schema, `Some(Err(why))` when it is damaged, or `None` when it is missing.
    fn schema(&self) -> io::Result<Option<Result<u32, String>>> {
        match read_schema(&self.path()) {
            Ok(schema) => Ok(Some(schema)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The backups by number, oldest first, each with its schema or why it is damaged.
    fn backups(&self) -> io::Result<Vec<(u64, Result<u32, String>)>> {
        let entries = match fs::read_dir(self.backups_dir()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut backups = Vec::new();
        for entry in entries {
            let entry = entry?;
            // Anything not named by a number is not a backup, such as a copy in progress.
            let Some(number) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };
            backups.push((number, read_schema(&entry.path())?));
        }
        backups.sort_by_key(|(number, _)| *number);
        Ok(backups)
    }

    fn write_store(&self, schema: u32) -> io::Result<()> {
        write_atomically(&self.path(), schema.to_string().as_bytes())
    }
}

/// Reads the schema a store file holds, or why it is damaged.
fn read_schema(path: &Path) -> io::Result<Result<u32, String>> {
    let text = fs::read_to_string(path)?;
    Ok(text
        .trim()
        .parse()
        .map_err(|_| format!("the store {} is damaged: {text:?}", path.display())))
}

fn copy_atomically(from: &Path, to: &Path) -> io::Result<()> {
    write_atomically(to, &fs::read(from)?)
}

/// Writes `bytes` to a temp file beside `path`, syncs it, and renames it into place.
fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    fs::write(&temp, bytes)?;
    File::open(&temp)?.sync_all()?;
    fs::rename(&temp, path)
}
