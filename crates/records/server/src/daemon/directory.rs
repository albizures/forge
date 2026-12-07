//! The daemon's directory, its lock and its socket. Copied from forge-workspaces, which copied
//! the broker's: Tools share no listener code.
use super::cannot;
use forge_records_app::RegistrationError;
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

pub(crate) const SOCKET: &str = "records.sock";
pub(crate) const LOCK: &str = "records.lock";
pub(crate) const DATABASE: &str = "records.sqlite3";

/// A directory's lock, which this process holds until it drops it. The daemon holds it while it
/// runs.
pub(crate) struct Lock(File);

impl Lock {
    /// Takes the lock of a directory that exists, creating its file if needed.
    pub(crate) fn take(directory: &Path) -> Result<Self, RegistrationError> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(directory.join(LOCK))
            .map_err(|error| cannot("open its lock", &error))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self(lock)),
            Err(TryLockError::WouldBlock) => Err(RegistrationError::new(
                "refused",
                "a daemon already runs in this directory.",
            )),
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

/// A directory whose lock this process holds. Only such a holder touches the socket.
pub(super) struct LockedDirectory {
    socket: PathBuf,
    // Dropped after the socket is removed.
    _lock: Lock,
}

impl LockedDirectory {
    pub(super) fn lock(directory: &Path) -> Result<Self, RegistrationError> {
        let socket = directory.join(SOCKET);
        fits(&socket)?;
        prepare(directory)?;
        Ok(Self {
            socket,
            _lock: Lock::take(directory)?,
        })
    }

    /// Makes the socket, in place of one a dead daemon left.
    pub(super) fn bind(&self) -> Result<UnixListener, RegistrationError> {
        match fs::symlink_metadata(&self.socket) {
            Ok(found) if found.file_type().is_socket() => {
                fs::remove_file(&self.socket)
                    .map_err(|error| cannot("remove a stale socket", &error))?;
            }
            Ok(_) => {
                return Err(RegistrationError::new(
                    "refused",
                    format!("{SOCKET} in this directory is not a socket."),
                ));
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
    }
}

/// Refuses a socket path too long to bind whole, before anything is made.
fn fits(socket: &Path) -> Result<(), RegistrationError> {
    let bytes = socket.as_os_str().len();
    if bytes > SOCKET_PATH_MAX_BYTES {
        return Err(RegistrationError::new(
            "refused",
            format!(
                "the socket's path would be {bytes} bytes long, and the longest that can be bound is {SOCKET_PATH_MAX_BYTES}. Choose a shorter directory."
            ),
        ));
    }
    Ok(())
}

/// Creates the directory if needed. One that others can enter is refused rather than changed,
/// because it may hold more than forge-records' files.
fn prepare(directory: &Path) -> Result<(), RegistrationError> {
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
        return Err(RegistrationError::new(
            "refused",
            "another user owns the daemon's directory.",
        ));
    }
    if found.mode() & 0o777 != 0o700 {
        return Err(RegistrationError::new(
            "refused",
            "other users may enter the daemon's directory, or its owner may not. Its mode must be 0700.",
        ));
    }
    Ok(())
}
