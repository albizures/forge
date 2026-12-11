//! The daemon: one per directory, serving HTTP with JSON bodies on an owner-only socket. It alone
//! opens the store, holds it for its whole run, and serves every operation.
mod directory;
mod identity;
mod listener;
pub(crate) mod log;
mod observe;
mod peer;
mod router;
mod starts;

use crate::{
    build::Build,
    clock,
    failure::{Failure, Word},
    limits::Limits,
    signing::Signing,
    store::Store,
    wire::status::DaemonStatus,
};
pub(crate) use directory::Lock;
use directory::LockedDirectory;
use std::{path::PathBuf, time::Duration};
use tokio::{
    net::UnixListener,
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
    sync::oneshot,
    task::JoinHandle,
};

/// What a daemon needs to know to start.
pub struct DaemonConfig {
    /// Holds its socket, lock, database and signing key.
    pub directory: PathBuf,
    /// Time limits. The binary always uses the defaults.
    pub limits: Limits,
    /// Which build to be. The binary is always its own build.
    pub build: Build,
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
    signing: Signing,
    /// The daemon's directory, which holds the per-Start logs.
    directory: PathBuf,
    /// How long after it was reserved a Start the CLI never settled reads as uncertain.
    launch: Duration,
    /// How long it waits for herdr to answer when it observes a Start.
    lookup: Duration,
    /// How long it waits for one `workshop` command when it observes a Start.
    workshop: Duration,
}

impl Daemon {
    /// Takes the directory's lock, opens its database and serves its socket.
    ///
    /// # Errors
    ///
    /// Fails if another daemon holds the lock, the directory, the database or the signing key is
    /// not fit for use, or the socket cannot be made.
    pub fn start(config: DaemonConfig) -> Result<Self, Failure> {
        Self::launch(config, |_| Ok(())).map(|(daemon, ())| daemon)
    }

    /// Starts as [`Daemon::start`] does, running `before_bind` inside the daemon's runtime once
    /// the store is open and before the socket exists.
    fn launch<T>(
        config: DaemonConfig,
        before_bind: impl FnOnce(&Runtime) -> Result<T, Failure>,
    ) -> Result<(Self, T), Failure> {
        let DaemonConfig {
            directory,
            limits,
            build,
        } = config;
        let locked = LockedDirectory::lock(&directory)?;
        // Read only to refuse one this crew cannot follow: the CLI reads it again for each Start.
        crate::config::Config::read(&directory)?;
        let store = Store::open(&directory, limits.database)?;
        let signing = Signing::open(&directory)?;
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
        let status = DaemonStatus {
            build,
            started: clock::now()?,
            directory: directory.to_string_lossy().into_owned(),
        };
        let shared = Shared {
            store,
            signing,
            directory,
            launch: limits.launch,
            lookup: limits.lookup,
            workshop: limits.workshop,
        };
        let (stop, stopped) = oneshot::channel();
        let server = runtime.spawn(
            axum::serve(
                listener::OwnerOnly::new(listener),
                router::router(status, shared),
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
            limits,
        };
        Ok((daemon, prepared))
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

/// Runs a daemon until the process gets SIGTERM or SIGINT, then stops it cleanly. The signals are
/// taken before the socket is bound, so either one any time after the socket exists stops it
/// cleanly too.
pub(crate) fn run_until_signalled(config: DaemonConfig) -> Result<(), Failure> {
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

fn cannot(what: &str, error: &std::io::Error) -> Failure {
    Failure::new(
        Word::DaemonUnavailable,
        format!("the daemon could not {what} ({error})."),
    )
}
