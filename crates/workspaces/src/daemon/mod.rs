//! The daemon: one per directory, serving HTTP with JSON bodies on an owner-only socket. It alone
//! opens the store, holds it for its whole run, and serves every operation.
mod directory;
mod doctor;
mod here;
mod listener;
pub(crate) mod log;
mod peer;
mod projects;
mod recover;
mod removal;
mod router;
mod select;
mod workspaces;
mod worktrees;

use crate::{
    build::Build,
    clock,
    failure::{Failure, Word},
    git::Git,
    limits::Limits,
    store::Store,
    wire::status::DaemonStatus,
};
pub(crate) use directory::Lock;
use directory::LockedDirectory;
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};
use tokio::{
    net::UnixListener,
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
    sync::oneshot,
    task::JoinHandle,
};

/// What a daemon needs to know to start.
pub struct DaemonConfig {
    /// Holds its socket, lock and database.
    pub directory: PathBuf,
    /// Time limits. The binary always uses the defaults.
    pub limits: Limits,
    /// Which build to be. The binary is always its own build.
    pub build: Build,
    /// The git program it runs; none means `git`, found on its `PATH`. The binary always uses
    /// that, and tests name a wrapper here to make git fail or hang.
    pub git: Option<PathBuf>,
}

/// A running daemon. Dropping it stops it.
pub struct Daemon {
    running: Option<Running>,
    limits: Limits,
}

struct Running {
    runtime: Runtime,
    stop: oneshot::Sender<()>,
    server: JoinHandle<std::io::Result<()>>,
    // Dropped last: the socket and the lock outlive everything that uses them.
    directory: LockedDirectory,
}

/// What operations act on.
struct Shared {
    store: Store,
    git: Git,
    /// The mutation lane: every operation that changes git state or the Worktree Root holds it
    /// for its whole run, so that two never race on one Repository's git metadata. Reads do not
    /// take it.
    lane: Mutex<()>,
}

impl Shared {
    fn new(store: Store, git: Git) -> Self {
        Self {
            store,
            git,
            lane: Mutex::new(()),
        }
    }

    /// Waits for the mutation lane, and holds it until the guard is dropped.
    fn mutation_lane(&self) -> MutexGuard<'_, ()> {
        // It guards no data, so a panic while it was held leaves nothing to distrust.
        self.lane.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Daemon {
    /// Takes the directory's lock, opens its database and serves its socket.
    ///
    /// # Errors
    ///
    /// Fails if another daemon holds the lock, the directory or the database is not fit for use,
    /// or the socket cannot be made.
    pub fn start(config: DaemonConfig) -> Result<Self, Failure> {
        let DaemonConfig {
            directory,
            limits,
            build,
            git,
        } = config;
        let git = git.map_or_else(Git::default, Git::new);
        let locked = LockedDirectory::lock(&directory)?;
        let store = Store::open(&directory, limits.database)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| cannot("start", &error))?;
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
        let status = DaemonStatus {
            build,
            started: clock::now()?,
            directory: directory.to_string_lossy().into_owned(),
        };
        let (stop, stopped) = oneshot::channel();
        let server = runtime.spawn(
            axum::serve(
                listener::OwnerOnly::new(listener),
                router::router(status, Shared::new(store, git)),
            )
            .with_graceful_shutdown(async {
                // A dropped sender also means stop.
                let _ = stopped.await;
            })
            .into_future(),
        );
        Ok(Self {
            running: Some(Running {
                runtime,
                stop,
                server,
                directory: locked,
            }),
            limits,
        })
    }

    /// Stops: accepts nothing more, gives received commands a moment to finish, closes the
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
        let drain = self.limits.drain;
        let drained = runtime.block_on(async { tokio::time::timeout(drain, server).await.is_ok() });
        if !drained {
            tracing::warn!("stopping with commands unfinished");
        }
        // Ends every remaining task, and with the last one the store. A command already in the
        // database commits or not; its caller retries.
        runtime.shutdown_timeout(self.limits.database + drain);
        drop(directory);
        tracing::info!("stopped");
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// Runs a daemon until the process gets SIGTERM or SIGINT.
pub(crate) fn run_until_signalled(config: DaemonConfig) -> Result<(), Failure> {
    let daemon = Daemon::start(config)?;
    if let Some(running) = &daemon.running {
        running.runtime.block_on(async {
            let mut terminate =
                signal(SignalKind::terminate()).map_err(|error| cannot("take signals", &error))?;
            let mut interrupt =
                signal(SignalKind::interrupt()).map_err(|error| cannot("take signals", &error))?;
            std::future::poll_fn(|context| {
                if terminate.poll_recv(context).is_ready() {
                    return std::task::Poll::Ready(());
                }
                interrupt.poll_recv(context).map(|_| ())
            })
            .await;
            Ok(())
        })?;
    }
    daemon.stop();
    Ok(())
}

fn cannot(what: &str, error: &std::io::Error) -> Failure {
    Failure::new(
        Word::DaemonUnavailable,
        format!("the daemon could not {what} ({error})."),
    )
}
