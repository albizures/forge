//! The daemon's directory, its lock and its socket.
use super::cannot;
use crate::{
    failure::Failure,
    paths::{LOCK, SOCKET},
};
use std::{
    fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError},
    io::{self, ErrorKind},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        net::UnixListener,
    },
    path::{Path, PathBuf},
};

/// A directory whose lock this process holds. Only such a holder touches the socket.
pub(super) struct LockedDirectory {
    socket: PathBuf,
    lock: File,
}

impl LockedDirectory {
    pub(super) fn lock(directory: &Path) -> Result<Self, Failure> {
        prepare(directory)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(directory.join(LOCK))
            .map_err(|error| cannot("open its lock", &error))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self {
                socket: directory.join(SOCKET),
                lock,
            }),
            Err(TryLockError::WouldBlock) => {
                Err(Failure::refused("a daemon already runs in this directory."))
            }
            Err(TryLockError::Error(error)) => Err(cannot("take its lock", &error)),
        }
    }

    /// Makes the socket, in place of one a dead daemon left.
    pub(super) fn bind(&self) -> Result<UnixListener, Failure> {
        match fs::symlink_metadata(&self.socket) {
            Ok(found) if found.file_type().is_socket() => {
                fs::remove_file(&self.socket)
                    .map_err(|error| cannot("remove a stale socket", &error))?;
            }
            Ok(_) => {
                return Err(Failure::refused(format!(
                    "{SOCKET} in this directory is not a socket."
                )));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(cannot("look at its socket", &error)),
        }
        // Between the two steps the directory's mode keeps others out.
        let bind = || {
            let listener = UnixListener::bind(&self.socket)?;
            fs::set_permissions(&self.socket, Permissions::from_mode(0o600))?;
            listener.set_nonblocking(true)?;
            io::Result::Ok(listener)
        };
        bind().map_err(|error| cannot("make its socket", &error))
    }
}

impl Drop for LockedDirectory {
    fn drop(&mut self) {
        // One that stays is stale, and the next holder of the lock removes it.
        match fs::symlink_metadata(&self.socket) {
            Ok(found) if found.file_type().is_socket() => {
                if let Err(error) = fs::remove_file(&self.socket) {
                    tracing::warn!(%error, "the socket could not be removed");
                }
            }
            _ => {}
        }
        // Unlocked explicitly, because a process being started may briefly share the open file.
        if let Err(error) = self.lock.unlock() {
            tracing::warn!(%error, "the lock could not be released");
        }
    }
}

/// Creates the directory if needed. One that others can enter is refused rather than changed,
/// because it may hold more than the broker's files.
fn prepare(directory: &Path) -> Result<(), Failure> {
    let create = || {
        if let Some(parent) = directory.parent() {
            fs::create_dir_all(parent)?;
        }
        match DirBuilder::new().mode(0o700).create(directory) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
            _ => fs::metadata(directory),
        }
    };
    let found = create().map_err(|error| cannot("make its directory", &error))?;
    if found.uid() != rustix::process::geteuid().as_raw() {
        return Err(Failure::refused(
            "another user owns the daemon's directory.",
        ));
    }
    if found.mode() & 0o777 != 0o700 {
        return Err(Failure::refused(
            "other users may enter the daemon's directory, or its owner may not. Its mode must be 0700.",
        ));
    }
    Ok(())
}
