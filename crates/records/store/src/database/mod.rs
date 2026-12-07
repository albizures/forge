//! The database file: created at the current schema, checked before use, and migrated forward
//! with a backup first. Any other file is refused untouched, each kind with its own error code.
mod checks;
mod migration;
mod open;
#[cfg(unix)]
mod restore;

pub use checks::{
    DAMAGED, MIGRATION_FAILED, MISSING, NOT_A_DATABASE, NOT_RECORDS, REFUSED, UNKNOWN_SCHEMA,
    WRITE_AHEAD_LOG, needs_operator,
};
pub use open::SCHEMA;
pub(crate) use open::{in_memory, open};
#[cfg(unix)]
pub use restore::{Restored, SET_ASIDE, restore};

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// The folder beside the database that holds its backups, which are never deleted.
pub const BACKUPS: &str = "backups";

/// Where a database lives: its file, and the folder that holds it, its journal and its backups.
pub(crate) struct Location {
    path: PathBuf,
}

impl Location {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
        }
    }

    /// The database's file name, as messages show it.
    fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    fn directory(&self) -> &Path {
        match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        }
    }

    fn beside(&self, suffix: &str) -> PathBuf {
        let mut name = OsString::from(self.path.as_os_str());
        name.push(suffix);
        PathBuf::from(name)
    }

    fn journal(&self) -> PathBuf {
        self.beside("-journal")
    }
}
