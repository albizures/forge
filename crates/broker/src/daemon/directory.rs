//! The daemon's directory, its lock and its socket.
use super::cannot;
use crate::{
    failure::Failure,
    paths::{LOCK, SOCKET},
};
use forge_tool_contract::SOCKET_PATH_MAX_BYTES;
use std::{
    fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError},
    io::{self, ErrorKind},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        net::UnixListener,
    },
    path::{Path, PathBuf},
};

/// A directory's lock, which this process holds until it drops it. The daemon holds it while it
/// runs, and a restore while it changes the directory.
pub(crate) struct Lock(File);

impl Lock {
    /// Takes the lock of a directory that exists, creating its file if needed.
    pub(crate) fn take(directory: &Path) -> Result<Self, Failure> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(directory.join(LOCK))
            .map_err(|error| cannot("open its lock", &error))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self(lock)),
            Err(TryLockError::WouldBlock) => {
                Err(Failure::refused("a daemon already runs in this directory."))
            }
            Err(TryLockError::Error(error)) => Err(cannot("take its lock", &error)),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Unlocked explicitly, because a process being started may briefly share the open file.
        if let Err(error) = self.0.unlock() {
            tracing::warn!(%error, "the lock could not be released");
        }
    }
}

/// A directory whose lock this process holds. Only such a holder touches its sockets.
pub(super) struct LockedDirectory {
    directory: PathBuf,
    /// The sockets it made, which it removes when it is dropped.
    bound: Vec<PathBuf>,
    // Dropped after the sockets are removed.
    _lock: Lock,
}

impl LockedDirectory {
    pub(super) fn lock(directory: &Path) -> Result<Self, Failure> {
        fits(&directory.join(SOCKET))?;
        prepare(directory)?;
        Ok(Self {
            directory: directory.to_owned(),
            bound: Vec::new(),
            _lock: Lock::take(directory)?,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.directory
    }

    /// Refuses a socket of this name whose path is too long to bind, before anything is bound.
    pub(super) fn fits(&self, name: &str) -> Result<(), Failure> {
        fits(&self.directory.join(name))
    }

    /// Makes the socket of this name, in place of one a dead daemon left.
    pub(super) fn bind(&mut self, name: &str) -> Result<UnixListener, Failure> {
        let socket = self.directory.join(name);
        self.clear(name)?;
        // Between the two steps the directory's mode keeps others out.
        let bind = || {
            let listener = UnixListener::bind(&socket)?;
            fs::set_permissions(&socket, Permissions::from_mode(0o600))?;
            listener.set_nonblocking(true)?;
            io::Result::Ok(listener)
        };
        let listener = bind().map_err(|error| cannot("make its socket", &error))?;
        self.bound.push(socket);
        Ok(listener)
    }

    /// Removes a socket of this name that a dead daemon left. Anything else of that name is
    /// refused, not removed.
    pub(super) fn clear(&self, name: &str) -> Result<(), Failure> {
        let socket = self.directory.join(name);
        match fs::symlink_metadata(&socket) {
            Ok(found) if found.file_type().is_socket() => {
                fs::remove_file(&socket).map_err(|error| cannot("remove a stale socket", &error))
            }
            Ok(_) => Err(Failure::refused(format!(
                "{name} in this directory is not a socket."
            ))),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(cannot("look at its socket", &error)),
        }
    }
}

impl Drop for LockedDirectory {
    fn drop(&mut self) {
        // One that stays is stale, and the next holder of the lock removes it.
        for socket in &self.bound {
            match fs::symlink_metadata(socket) {
                Ok(found) if found.file_type().is_socket() => {
                    if let Err(error) = fs::remove_file(socket) {
                        tracing::warn!(%error, "a socket could not be removed");
                    }
                }
                _ => {}
            }
        }
    }
}

/// Refuses a socket path too long to bind whole, before anything is made.
fn fits(socket: &Path) -> Result<(), Failure> {
    let bytes = socket.as_os_str().len();
    if bytes > SOCKET_PATH_MAX_BYTES {
        return Err(Failure::refused(format!(
            "the socket's path would be {bytes} bytes long, and the longest that can be bound is {SOCKET_PATH_MAX_BYTES}. Choose a shorter directory."
        )));
    }
    Ok(())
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
