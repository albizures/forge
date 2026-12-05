//! The lock every mutating command holds for its whole run.

use crate::home::ForgeHome;
use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{Read, Seek, Write},
    os::unix::fs::OpenOptionsExt,
};

/// An exclusive `flock` on `forgeup.lock`, released when dropped.
#[derive(Debug)]
pub(crate) struct Lock {
    _file: File,
}

impl Lock {
    /// Creates Forge Home if needed, takes the lock without waiting, writes this process's pid
    /// into the lock file, and removes the temp files a crashed run left.
    ///
    /// The caller must have checked that Forge Home is safe to write.
    pub(crate) fn take(home: &ForgeHome) -> Result<Self, String> {
        let root = home.root();
        home.ensure_dir(root)
            .map_err(|error| format!("could not create {}: {error}", root.display()))?;
        let path = home.lock_file();
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(|error| format!("could not open {}: {error}", path.display()))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                let mut pid = String::new();
                // The holder may not have written its pid yet; then it is unknown.
                let _ = file.read_to_string(&mut pid);
                let pid = pid.trim();
                let pid = if pid.is_empty() { "unknown" } else { pid };
                return Err(format!("another forgeup is running (pid {pid})"));
            }
            Err(TryLockError::Error(error)) => {
                return Err(format!("could not lock {}: {error}", path.display()));
            }
        }
        let written = file
            .set_len(0)
            .and_then(|()| file.rewind())
            .and_then(|()| writeln!(file, "{}", std::process::id()));
        written.map_err(|error| format!("could not write {}: {error}", path.display()))?;
        home.remove_stale_temps()
            .map_err(|error| format!("could not remove a crashed run's temp files: {error}"))?;
        Ok(Self { _file: file })
    }
}
