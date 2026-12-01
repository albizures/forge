//! Launching a Child. It is never launched twice, and once it may run nothing of it is removed.
use super::{Shared, prompt};
use crate::{
    failure::{Failure, Word},
    herdr::{self, NewAgent, NewTab, Unanswered},
    store::{Begun, Launch, Store, Whom},
    wire::spawn::{Place, Spawn, Spawned},
};
use serde_json::{Map, Value};
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::time::{Instant, timeout_at};

/// The only protocol of herdr that launches were tried with.
const PROTOCOL: u64 = 22;

/// Answers with what became of a Spawn, having launched it unless an earlier attempt did.
pub(super) async fn spawn(shared: Arc<Shared>, request: Arc<Spawn>) -> Result<Spawned, Failure> {
    let asked = Arc::clone(&request);
    if !on_store(&shared, move |store| store.has_spawn(&asked)).await? {
        check_herdr(&request.herdr, shared.limits.lookup).await?;
        let asked = Arc::clone(&request);
        if let Begun::Now(launch) =
            on_store(&shared, move |store| store.begin_spawn(&asked)).await?
        {
            let name = launch.name.clone();
            let spawning = Spawning {
                shared: Arc::clone(&shared),
                request: Arc::clone(&request),
                launch,
            };
            if let Err(failure) = spawning.run().await {
                // Not left pending. Should this fail too, the next start of a daemon does it.
                let _ = spawning.give_up().await;
                return Err(Failure::new(
                    Word::Unknown,
                    format!("{name} was being spawned, and {}", failure.message),
                )
                .next(format!("broker agents {name}; it shows what is known.")));
            }
        }
    }
    result(&shared, &request.id).await
}

/// Waits until it is known, or given up on, what became of a Spawn.
async fn result(shared: &Arc<Shared>, spawn: &str) -> Result<Spawned, Failure> {
    let mut changes = shared.store.changes();
    loop {
        changes.mark_unchanged();
        let id = spawn.to_owned();
        if let Some(spawned) = on_store(shared, move |store| store.spawned(&id)).await? {
            tracing::info!(
                spawn,
                name = spawned.name,
                result = spawned.result.as_str(),
                "spawned"
            );
            return Ok(spawned);
        }
        // Fails only once the store is gone, and this with it.
        let _ = changes.changed().await;
    }
}

async fn on_store<T: Send + 'static>(
    shared: &Arc<Shared>,
    what: impl FnOnce(&Store) -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    let shared = Arc::clone(shared);
    tokio::task::spawn_blocking(move || what(&shared.store))
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, "a step of a Spawn did not finish");
            Err(Failure::new(
                Word::BrokerUnavailable,
                "the daemon failed while doing this.",
            ))
        })
}

/// Refuses a herdr that no launch was tried with.
async fn check_herdr(socket: &str, limit: Duration) -> Result<(), Failure> {
    let asked = herdr::protocol(Path::new(socket));
    match within(Instant::now() + limit, asked).await {
        Ok(PROTOCOL) => Ok(()),
        Ok(other) => Err(Failure::refused(format!(
            "this herdr speaks protocol {other}, and spawning was tried with {PROTOCOL} only."
        ))
        .next("tell your user. Everything but spawning works.")),
        Err(error) => {
            log(&error);
            Err(Failure::refused(match error {
                Unanswered::NotSent(_) => "no herdr answers on the socket given.",
                _ => "this herdr does not say which protocol it speaks.",
            }))
        }
    }
}

async fn within<T>(
    deadline: Instant,
    asked: impl Future<Output = Result<T, Unanswered>>,
) -> Result<T, Unanswered> {
    timeout_at(deadline, asked)
        .await
        .unwrap_or_else(|_| Err(Unanswered::Lost(io::ErrorKind::TimedOut.into())))
}

fn log(error: &Unanswered) {
    // Not its socket, which comes from an environment.
    tracing::info!(%error, "herdr");
}

/// A Child that is stored, on its way to a pane.
struct Spawning {
    shared: Arc<Shared>,
    request: Arc<Spawn>,
    launch: Launch,
}

impl Spawning {
    /// Launches the Child and waits until its result is stored.
    async fn run(&self) -> Result<(), Failure> {
        let deadline = Instant::now() + self.shared.limits.spawn;
        if self.launch(deadline).await? {
            let id = self.request.id.clone();
            on_store(&self.shared, move |store| store.accepted(&id)).await?;
            self.look_until(deadline).await?;
        }
        self.give_up().await
    }

    async fn give_up(&self) -> Result<(), Failure> {
        let id = self.request.id.clone();
        on_store(&self.shared, move |store| store.give_up(&id)).await
    }

    /// Whether herdr accepted to start the Child.
    async fn launch(&self, deadline: Instant) -> Result<bool, Failure> {
        let socket = Path::new(&self.request.herdr);
        let tab = NewTab {
            workspace: &self.request.workspace,
            directory: &self.request.directory,
            label: &self.launch.name,
            environment: environment(&self.request),
        };
        let place = match within(deadline, herdr::open_tab(socket, tab)).await {
            Ok(place) => place,
            Err(error) => {
                log(&error);
                return Ok(false);
            }
        };
        tracing::info!(
            spawn = self.request.id,
            tab = place.tab,
            pane = place.pane,
            "opened"
        );
        self.record(&place).await?;
        let name = format!("broker-{}", &self.launch.session[..8]);
        let arguments = self.arguments();
        let agent = NewAgent {
            name: &name,
            vendor: self.request.vendor,
            pane: &place.pane,
            arguments: &arguments,
            limit: self.shared.limits.spawn,
        };
        while self.prompt(&place.pane, deadline).await {
            match within(deadline, herdr::start_agent(socket, &agent)).await {
                Ok(()) => return Ok(true),
                // Since the prompt was seen, something was run there. It launched nothing.
                Err(Unanswered::Refused(code)) if code == herdr::PANE_BUSY => {}
                Err(error) => {
                    log(&error);
                    return Ok(false);
                }
            }
        }
        tracing::info!(spawn = self.request.id, "no prompt");
        Ok(false)
    }

    async fn record(&self, place: &Place) -> Result<(), Failure> {
        let (id, place) = (self.request.id.clone(), place.clone());
        on_store(&self.shared, move |store| store.opened(&id, &place)).await
    }

    /// Returns once the shell is at its prompt, or else false at the deadline.
    async fn prompt(&self, pane: &str, deadline: Instant) -> bool {
        let limits = &self.shared.limits;
        let socket = Path::new(&self.request.herdr);
        let mut before = None;
        loop {
            let asked = herdr::bare_shell(socket, pane);
            let shell = within(deadline.min(Instant::now() + limits.lookup), asked)
                .await
                .unwrap_or_else(|error| {
                    log(&error);
                    None
                })
                .filter(|shell| prompt::edits_a_line(*shell));
            if shell.is_some() && shell == before {
                return Instant::now() < deadline;
            }
            before = shell;
            if Instant::now() + limits.prompt >= deadline {
                return false;
            }
            tokio::time::sleep(limits.prompt).await;
        }
    }

    /// Looks for the Child until it was seen, or the deadline.
    async fn look_until(&self, deadline: Instant) -> Result<(), Failure> {
        loop {
            let (shared, id) = (Arc::clone(&self.shared), self.request.id.clone());
            let seen = tokio::task::spawn_blocking(move || {
                shared.check(&Whom::Spawned(&id));
                shared.store.spawned(&id).map(|found| found.is_some())
            });
            // One that did not finish did not see it.
            if seen.await.unwrap_or(Ok(false))? {
                return Ok(());
            }
            let next = Instant::now() + self.shared.limits.look;
            if next >= deadline {
                return Ok(());
            }
            tokio::time::sleep_until(next).await;
        }
    }

    /// Everything the vendor's program is started with.
    fn arguments(&self) -> Vec<String> {
        let Launch {
            name,
            session,
            parent,
            message,
        } = &self.launch;
        let parent = parent.as_deref().unwrap_or("the Operator");
        let read = match message {
            Some(message) => format!("broker read {}", message.conversation),
            None => "broker instructions".to_owned(),
        };
        let mut arguments = self.request.arguments.clone();
        let own = [
            "--session-id",
            session,
            "--name",
            name,
            &format!(
                "You are the broker Agent {name}, spawned by {parent}. Run: broker guide. \
                 Then run: {read}, and do what it says. If the broker refuses either command, \
                 stop and say so here; do not register."
            ),
        ];
        arguments.extend(own.map(str::to_owned));
        arguments
    }
}

/// What the tab's environment gets, and nothing else.
fn environment(request: &Spawn) -> Value {
    let mut environment = Map::new();
    if request.account.said {
        let variable = request.vendor.account_variable();
        environment.insert(variable.into(), request.account.directory.clone().into());
    }
    if let Some(socket) = &request.broker_socket {
        environment.insert("BROKER_SOCKET".into(), socket.clone().into());
    }
    environment.into()
}
