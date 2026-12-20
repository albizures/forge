//! The daemon: one per directory, serving HTTP with JSON bodies on an owner-only socket. It does
//! nothing that no command asks for.
mod config;
mod directory;
mod events;
mod listener;
mod listening;
pub(crate) mod log;
mod peer;
mod router;
mod tokens;
mod waiting;

use crate::{
    build::Build,
    clock,
    failure::{Failure, Word},
    identity::Session,
    limits::Limits,
    listeners::Listeners,
    paths::{RESTRICTED_SOCKET, SOCKET},
    store::{Attending, Store},
    waits::Waits,
    wire::{Hinted, status::DaemonStatus},
};
use config::Config;
pub(crate) use directory::Lock;
use directory::LockedDirectory;
use std::{path::PathBuf, sync::Arc};
use tokens::Bearer;
use tokio::{
    net::UnixListener,
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
    sync::watch,
    task::JoinHandle,
};
use waiting::Waiting;

/// What a daemon needs to know to start.
pub struct DaemonConfig {
    /// Holds its socket, lock and database.
    pub directory: PathBuf,
    /// Time limits. The binary always uses the defaults.
    pub limits: Limits,
    /// Which broker to be. The binary is always its own build.
    pub build: Build,
}

/// A running daemon. Dropping it stops it.
pub struct Daemon {
    running: Option<Running>,
    limits: Limits,
}

struct Running {
    runtime: Runtime,
    /// Dropped to stop serving both sockets.
    stop: watch::Sender<()>,
    /// Dropped to end all pending waits.
    waits: watch::Sender<()>,
    servers: Vec<JoinHandle<std::io::Result<()>>>,
    // Dropped last: the socket and the lock outlive everything that uses them.
    directory: LockedDirectory,
}

/// What is said of a command that the daemon did not finish.
const UNFINISHED: &str = "the daemon failed while doing this.";

/// What commands act on.
struct Shared {
    store: Store,
    waits: Arc<Waits>,
    listeners: Arc<Listeners>,
    /// Whether the Restricted Socket is on, which needs a trusted Issuer.
    restricted: bool,
}

impl Shared {
    /// Who is about to see a Message.
    fn attending(&self) -> Attending<'_> {
        Attending {
            waits: &self.waits,
            listeners: &self.listeners,
        }
    }

    /// Answers a caller that acts through this Session, and adds whether the Session it runs in takes
    /// Notices. One that is not known does not: a `wait` too many is harmless, and an agent that goes
    /// idle unwoken is not.
    fn hinted<T>(
        &self,
        bearer: Option<&Bearer>,
        acting: &Session,
        beside_token: Option<&Session>,
        answer: impl FnOnce() -> Result<T, Failure>,
    ) -> Result<Hinted<T>, Failure> {
        let asking = tokens::asking(bearer, acting, beside_token)?;
        let answer = answer()?;
        Ok(Hinted {
            takes_notices: asking.is_some_and(|caller| self.listeners.takes(&caller)),
            answer,
        })
    }

    /// Runs something that blocks on the store.
    async fn on_store<T: Send + 'static>(
        self: &Arc<Self>,
        what: impl FnOnce(&Store) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let shared = Arc::clone(self);
        tokio::task::spawn_blocking(move || what(&shared.store))
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, "a step of a command did not finish");
                Err(Failure::new(Word::BrokerUnavailable, UNFINISHED))
            })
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
        let mut locked = LockedDirectory::lock(&directory)?;
        let config = Config::read(locked.path())?;
        if config.restricted {
            locked.fits(RESTRICTED_SOCKET)?;
        }
        let store = Store::open(&directory, limits.database)?;
        if config.restricted && store.issuers()?.is_empty() {
            return Err(Failure::refused(format!(
                "the Restricted Socket is on in {}, and no Issuer is trusted, so no token could be accepted.",
                config::CONFIG
            ))
            .next(
                "turn it off, start the daemon, run forge-broker trust add <k4.public> --operator, then turn it on and restart.",
            ));
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| cannot("start", &error))?;
        let prepared = before_bind(&runtime)?;
        if !config.restricted {
            // So that a socket's being there says that it is on.
            locked.clear(RESTRICTED_SOCKET)?;
        }
        let mut listeners = vec![(locked.bind(SOCKET)?, tokens::Rule::Optional)];
        if config.restricted {
            listeners.push((locked.bind(RESTRICTED_SOCKET)?, tokens::Rule::Required));
        }
        tracing::info!(
            commit = build.commit,
            protocol = build.protocol,
            schema = build.schema,
            restricted = config.restricted,
            "started"
        );
        let status = DaemonStatus {
            build,
            started: clock::now()?,
            directory: directory.to_string_lossy().into_owned(),
        };
        let (stop, stopped) = watch::channel(());
        let (waits, stopping) = watch::channel(());
        let shared = Arc::new(Shared {
            store,
            waits: Arc::default(),
            listeners: Arc::default(),
            restricted: config.restricted,
        });
        let waiting = Waiting {
            shared: Arc::clone(&shared),
            sign: limits.sign,
            stopping,
        };
        let build = Arc::new(status.build.clone());
        let routes = router::router(status, waiting);
        let mut servers = Vec::new();
        for (listener, rule) in listeners {
            let _entered = runtime.enter();
            let listener = UnixListener::from_std(listener)
                .map_err(|error| cannot("listen on its socket", &error))?;
            let mut stopped = stopped.clone();
            servers.push(
                runtime.spawn(
                    axum::serve(
                        listener::OwnerOnly::new(listener),
                        router::checked(
                            tokens::layer(routes.clone(), Arc::clone(&shared), rule),
                            Arc::clone(&build),
                        ),
                    )
                    .with_graceful_shutdown(async move {
                        // A dropped sender also means stop.
                        let _ = stopped.changed().await;
                    })
                    .into_future(),
                ),
            );
        }
        let daemon = Self {
            running: Some(Running {
                runtime,
                stop,
                waits,
                servers,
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
            waits,
            servers,
            directory,
        } = running;
        drop(waits);
        drop(stop);
        let drain = self.limits.drain;
        let drained = runtime.block_on(async {
            let all = async {
                for server in servers {
                    // One that failed has ended too, so stopping goes on; what failed is logged.
                    match server.await {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => tracing::error!(%error, "a socket stopped serving"),
                        Err(error) => tracing::error!(%error, "a socket's server did not finish"),
                    }
                }
            };
            tokio::time::timeout(drain, all).await.is_ok()
        });
        if !drained {
            tracing::warn!("stopping with commands unfinished");
        }
        // Ends every remaining task, and with the last one the store. A command already in the
        // database commits or not; its caller is told that the answer was lost.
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
        Word::BrokerUnavailable,
        format!("the daemon could not {what} ({error})."),
    )
}
