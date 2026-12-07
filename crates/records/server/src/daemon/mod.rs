//! The running daemon: one per directory, serving HTTP on an owner-only Unix socket. It takes the
//! directory's lock, then opens and migrates the store, and only then binds the socket.
mod directory;
mod listener;
mod log;
mod peer;
mod router;

pub use log::start_log;

use crate::{Service, application};
use directory::{DATABASE, Lock, LockedDirectory};
use forge_records_app::RegistrationError;
use forge_records_rpc::{Build, DaemonStatus};
use forge_records_store::Restored;
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::UnixListener,
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
    sync::oneshot,
    task::JoinHandle,
};

/// How long a stopping daemon lets requests it has received finish.
const DRAIN: Duration = Duration::from_secs(1);

/// How long, after that, the rest of its work has to end.
const SHUTDOWN: Duration = Duration::from_secs(5);

/// What a daemon needs to know to start. It reads no environment variable.
pub struct DaemonConfig {
    /// Holds its socket, lock and database.
    pub directory: PathBuf,
    /// Which build to be. The binary is always its own build.
    pub build: Build,
}

/// A running daemon. Dropping it stops it.
pub struct Daemon {
    running: Option<Running>,
}

struct Running {
    runtime: Runtime,
    stop: oneshot::Sender<()>,
    server: JoinHandle<std::io::Result<()>>,
    // Dropped last: the socket and the lock outlive everything that uses them.
    directory: LockedDirectory,
}

impl Daemon {
    /// Creates the directory at 0700 if needed, takes its lock, opens and migrates its database,
    /// and then serves its socket.
    ///
    /// # Errors
    ///
    /// Fails if another daemon holds the lock, the directory or the database is not fit for use,
    /// or the socket cannot be made. A refused store or a failed migration has a code for which
    /// `forge_records_store::needs_operator` holds.
    pub fn start(config: DaemonConfig) -> Result<Self, RegistrationError> {
        Self::launch(config, |_| Ok(())).map(|(daemon, ())| daemon)
    }

    /// Starts as [`Daemon::start`] does, running `before_bind` inside the daemon's runtime once
    /// the store is open and before the socket exists.
    fn launch<T>(
        config: DaemonConfig,
        before_bind: impl FnOnce(&Runtime) -> Result<T, RegistrationError>,
    ) -> Result<(Self, T), RegistrationError> {
        let DaemonConfig { directory, build } = config;
        let locked = LockedDirectory::lock(&directory)?;
        let application = application(&directory.join(DATABASE))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| cannot("start", &error))?;
        let prepared = before_bind(&runtime)?;
        let listener = {
            let _entered = runtime.enter();
            UnixListener::from_std(locked.bind()?)
                .map_err(|error| cannot("listen on its socket", &error))?
        };
        tracing::info!(
            commit = build.commit,
            protocol = build.protocol,
            schema = build.schema,
            "started"
        );
        let started = now()?;
        let status = DaemonStatus {
            build: build.clone(),
            started: i64::try_from(started).map_err(|_| no_time())?,
            directory: directory.to_string_lossy().into_owned(),
        };
        let methods = router::methods(&Service::new(application, status));
        let (stop, stopped) = oneshot::channel();
        let server = runtime.spawn(
            axum::serve(
                listener::OwnerOnly::new(listener),
                router::router(build, started, methods),
            )
            .with_graceful_shutdown(async {
                // A dropped sender also means stop.
                let _ = stopped.await;
            })
            .into_future(),
        );
        let daemon = Self {
            running: Some(Running {
                runtime,
                stop,
                server,
                directory: locked,
            }),
        };
        Ok((daemon, prepared))
    }

    /// Stops: accepts nothing more, gives received requests a moment to finish, closes the
    /// database, and gives up the socket and then the lock.
    pub fn stop(mut self) {
        self.shut_down();
    }

    fn shut_down(&mut self) {
        let Some(running) = self.running.take() else {
            return;
        };
        let Running {
            runtime,
            stop,
            server,
            directory,
        } = running;
        // Fails only if the server has already ended.
        let _ = stop.send(());
        let drained = runtime.block_on(async { tokio::time::timeout(DRAIN, server).await.is_ok() });
        if !drained {
            tracing::warn!("stopping with requests unfinished");
        }
        // Ends every remaining task, and with the last one the store.
        runtime.shutdown_timeout(SHUTDOWN);
        drop(directory);
        tracing::info!("stopped");
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// Runs a daemon until the process gets SIGTERM or SIGINT, then stops it cleanly. The signals are
/// taken before the socket is bound, so either one any time after the socket exists stops it
/// cleanly too. It first sets umask 077, so every file it creates is owner-only.
///
/// # Errors
///
/// Fails as [`Daemon::start`] does, or when the signals cannot be taken.
pub fn run_until_signalled(config: DaemonConfig) -> Result<(), RegistrationError> {
    // Everything the daemon creates from here on is owner-only, whatever it inherited.
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let (daemon, (mut terminate, mut interrupt)) = Daemon::launch(config, |runtime| {
        let _entered = runtime.enter();
        let take = |kind| signal(kind).map_err(|error| cannot("take signals", &error));
        Ok((
            take(SignalKind::terminate())?,
            take(SignalKind::interrupt())?,
        ))
    })?;
    if let Some(running) = &daemon.running {
        running.runtime.block_on(std::future::poll_fn(|context| {
            if terminate.poll_recv(context).is_ready() {
                return std::task::Poll::Ready(());
            }
            interrupt.poll_recv(context).map(|_| ())
        }));
    }
    daemon.stop();
    Ok(())
}

/// `contract restore`: under the directory's lock, so never beneath a running daemon, puts back
/// the newest backup this build can open in place of a store from a later one, and sets that
/// store aside. The directory must exist; nothing else is made in it but the lock.
///
/// # Errors
///
/// Refuses while a daemon holds the lock, and fails as `forge_records_store::restore` does.
pub fn restore(directory: &Path) -> Result<Restored, RegistrationError> {
    let _lock = Lock::take(directory)?;
    forge_records_store::restore(&directory.join(DATABASE))
}

/// Now, in milliseconds since the Unix epoch.
fn now() -> Result<u64, RegistrationError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .ok_or_else(no_time)
}

fn no_time() -> RegistrationError {
    RegistrationError::new(
        "unknown",
        "this machine's clock shows no time that can be kept.",
    )
}

fn cannot(what: &str, error: &std::io::Error) -> RegistrationError {
    RegistrationError::new(
        "daemon-unavailable",
        format!("the daemon could not {what} ({error})."),
    )
}
