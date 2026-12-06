//! Starting a Child. It is never started twice, and once it may run nothing of it is removed, nor
//! its tab closed.
use super::{Shared, prompt};
use crate::{
    failure::{Failure, Word},
    herdr::{self, NewAgent, NewTab, Shell, Unanswered},
    paths::printable,
    store::{Begun, Failed, NewChild, Step, TabIs, Whom},
    wire::{
        Operation,
        sighting::State,
        spawn::{Place, Spawn, Spawned, Why},
    },
};
use serde_json::{Map, Value};
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::time::{Instant, timeout_at};

/// The only protocol of herdr that Spawns were tried with.
const PROTOCOL: u64 = 22;

/// Answers with what became of a Spawn, having started it unless an earlier attempt did.
pub(super) async fn spawn(shared: Arc<Shared>, request: Arc<Spawn>) -> Result<Spawned, Failure> {
    let asked = Arc::clone(&request);
    if !shared
        .on_store(move |store| store.has_spawn(&asked))
        .await?
    {
        check_herdr(&request.herdr, shared.limits.lookup).await?;
        let asked = Arc::clone(&request);
        if let Begun::Now(child) = shared
            .on_store(move |store| store.begin_spawn(&asked))
            .await?
        {
            let spawning = Spawning {
                shared: Arc::clone(&shared),
                request: Arc::clone(&request),
                child,
            };
            spawning.run().await?;
        }
    }
    // What it says of the database is not all there is to say of this Spawn.
    result(&shared, &request.id).await.unwrap_or_else(|_| {
        Err(unknown(
            &request,
            "the daemon could not read what became of this Spawn.",
        ))
    })
}

fn unknown(request: &Spawn, message: impl Into<String>) -> Failure {
    let failure = Failure::new(Word::Unknown, message);
    match request.check_if_lost() {
        Some(check) => failure.next(check),
        None => failure,
    }
}

/// Waits until it is known, or given up on, what became of a Spawn.
async fn result(shared: &Arc<Shared>, spawn: &str) -> Result<Result<Spawned, Failure>, Failure> {
    let mut changes = shared.store.changes();
    loop {
        changes.mark_unchanged();
        let id = spawn.to_owned();
        if let Some(outcome) = shared.on_store(move |store| store.outcome(&id)).await? {
            if let Ok(spawned) = &outcome {
                tracing::info!(
                    spawn,
                    name = spawned.name,
                    result = spawned.result.as_str(),
                    "spawned"
                );
            }
            return Ok(outcome);
        }
        // Fails only once the store is gone, and this with it.
        let _ = changes.changed().await;
    }
}

/// Refuses a herdr that no Spawn was tried with.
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
    child: NewChild,
}

impl Spawning {
    /// Starts the Child and waits until its result is stored. Fails if that could not be done.
    async fn run(&self) -> Result<(), Failure> {
        let deadline = Instant::now() + self.shared.limits.spawn;
        let mut step = self.start(deadline).await;
        if matches!(step, Step::Accepted) {
            // If this is not stored, it is owed, and goes with the next thing that is.
            let _ = self.settle(step).await;
            match self.look_until(deadline).await {
                Some(why) => step = Step::Uncertain(why),
                None => return Ok(()),
            }
        }
        let name = &self.child.name;
        let unstored = match &step {
            Step::Failed { because, tab } => Failed {
                name: name.clone(),
                replaces: self.request.replace,
                because: because.clone(),
                tab: tab.clone(),
                herdr: self.request.herdr.clone(),
            }
            .failure(),
            Step::Accepted | Step::Uncertain(_) => unknown(
                &self.request,
                format!("the daemon could not store what became of {name}, which may be running."),
            ),
        };
        self.settle(step).await.map_err(|_| unstored)
    }

    async fn settle(&self, step: Step) -> Result<(), Failure> {
        let id = self.request.id.clone();
        self.shared
            .on_store(move |store| store.settle(&id, step))
            .await
    }

    async fn start(&self, deadline: Instant) -> Step {
        let socket = Path::new(&self.request.herdr);
        let tab = NewTab {
            workspace: &self.request.workspace,
            directory: &self.request.directory,
            label: &self.child.name,
            environment: environment(&self.request),
        };
        let place = match within(deadline, herdr::open_tab(socket, tab)).await {
            Ok(place) => place,
            Err(error) => {
                log(&error);
                let because = match error {
                    Unanswered::NotSent(_) => "herdr could not be asked to open a tab".to_owned(),
                    Unanswered::Refused(code) if herdr::TAB_REFUSED.contains(&&*code) => {
                        format!("herdr refused to open a tab ({})", printable(&code))
                    }
                    Unanswered::Refused(_) => return Step::Uncertain(Why::Unclear),
                    Unanswered::Lost(_) | Unanswered::Unreadable => {
                        return Step::Uncertain(Why::Lost);
                    }
                };
                return Step::Failed { because, tab: None };
            }
        };
        tracing::info!(
            spawn = self.request.id,
            tab = place.tab,
            pane = place.pane,
            "opened"
        );
        if self.record(&place).await.is_err() {
            return Step::Failed {
                because: "the daemon could not store its tab".to_owned(),
                tab: Some((place, TabIs::Open)),
            };
        }
        let name = self.agent_name();
        let arguments = self.arguments();
        let agent = NewAgent {
            name: &name,
            vendor: self.request.vendor,
            pane: &place.pane,
            arguments: &arguments,
            limit: self.shared.limits.spawn,
        };
        while let Some(shell) = self.prompt(&place.pane, deadline).await {
            let error = match within(deadline, herdr::start_agent(socket, &agent)).await {
                Ok(()) => return Step::Accepted,
                Err(error) => error,
            };
            log(&error);
            let because = match error {
                // Since the prompt was seen, something was run there. It started nothing.
                Unanswered::Refused(code) if code == herdr::PANE_BUSY => continue,
                Unanswered::Refused(code) if herdr::START_REFUSED.contains(&&*code) => {
                    format!("herdr refused to start it ({})", printable(&code))
                }
                Unanswered::NotSent(_) => "herdr could not be asked to start it".to_owned(),
                Unanswered::Refused(_) => return Step::Uncertain(Why::Unclear),
                Unanswered::Lost(_) | Unanswered::Unreadable => return Step::Uncertain(Why::Lost),
            };
            let tab = self.close_if_bare(&place, &shell).await;
            return Step::Failed {
                because,
                tab: Some((place, tab)),
            };
        }
        tracing::info!(spawn = self.request.id, "no prompt");
        Step::Failed {
            because: "its shell never was at a prompt".to_owned(),
            tab: Some((place, TabIs::Open)),
        }
    }

    /// Closes a tab that nothing was started in, if it is known to be still no more than the
    /// shell that was at its prompt.
    async fn close_if_bare(&self, place: &Place, shell: &Shell) -> TabIs {
        let id = self.request.id.clone();
        let outcome = self.shared.on_store(move |store| store.outcome(&id)).await;
        // A Child that has acted all the same runs somewhere, and so may one of which this cannot
        // be told.
        if !matches!(outcome, Ok(None)) {
            return TabIs::Open;
        }
        let socket = Path::new(&self.request.herdr);
        let deadline = Instant::now() + self.shared.limits.lookup;
        let bare = async {
            Ok(herdr::is_alone(socket, place).await?
                && herdr::bare_shell(socket, &place.pane).await?.as_ref() == Some(shell)
                && shell.is_known()
                && prompt::edits_a_line(shell.process)
                && prompt::has_no_children(shell.process))
        };
        match within(deadline, bare).await {
            Ok(true) => {}
            Ok(false) => return TabIs::Open,
            Err(error) => {
                log(&error);
                return TabIs::Open;
            }
        }
        match within(deadline, herdr::close_tab(socket, &place.tab)).await {
            Ok(()) => {
                tracing::info!(spawn = self.request.id, tab = place.tab, "closed");
                TabIs::Closed
            }
            Err(error) => {
                log(&error);
                match error {
                    Unanswered::NotSent(_) => TabIs::Open,
                    Unanswered::Refused(code) if herdr::CLOSE_REFUSED.contains(&&*code) => {
                        TabIs::Open
                    }
                    Unanswered::Refused(_) | Unanswered::Lost(_) | Unanswered::Unreadable => {
                        TabIs::Unknown
                    }
                }
            }
        }
    }

    /// What herdr is to call it. A Name may be longer than herdr allows.
    fn agent_name(&self) -> String {
        format!("broker-{}", &self.child.session[..8])
    }

    async fn record(&self, place: &Place) -> Result<(), Failure> {
        let (id, place) = (self.request.id.clone(), place.clone());
        self.shared
            .on_store(move |store| store.opened(&id, &place))
            .await
    }

    /// Returns the shell once it is at its prompt, or else nothing at the deadline.
    async fn prompt(&self, pane: &str, deadline: Instant) -> Option<Shell> {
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
                .filter(|shell| prompt::edits_a_line(shell.process));
            if shell.is_some() && shell == before {
                return shell.filter(|_| Instant::now() < deadline);
            }
            before = shell;
            if Instant::now() + limits.prompt >= deadline {
                return None;
            }
            tokio::time::sleep(limits.prompt).await;
        }
    }

    /// Looks for the Child until it was seen. Otherwise says why to give up.
    async fn look_until(&self, deadline: Instant) -> Option<Why> {
        let socket = Path::new(&self.request.herdr);
        let name = self.agent_name();
        // As herdr said last.
        let mut idle = false;
        loop {
            let (shared, id) = (Arc::clone(&self.shared), self.request.id.clone());
            let seen = tokio::task::spawn_blocking(move || {
                shared.check(&Whom::Spawned(&id));
                shared.store.outcome(&id).map(|found| found.is_some())
            });
            // One that did not finish did not see it, nor did one that the database failed.
            if matches!(seen.await, Ok(Ok(true))) {
                return None;
            }
            let limit = deadline.min(Instant::now() + self.shared.limits.lookup);
            match within(limit, herdr::agent(socket, &name)).await {
                // The next look finds it.
                Ok(agent) if agent.is(self.request.vendor, &self.child.session) => idle = false,
                Ok(agent) if agent.state == State::Blocked => return Some(Why::Blocked),
                Ok(agent) => idle = agent.state == State::Idle,
                // It was there when herdr accepted to start it.
                Err(Unanswered::Refused(code)) if code == herdr::NO_AGENT => {
                    return Some(Why::Gone);
                }
                Err(error) => log(&error),
            }
            let next = Instant::now() + self.shared.limits.look;
            if next >= deadline {
                return Some(if idle { Why::Idle } else { Why::Unseen });
            }
            tokio::time::sleep_until(next).await;
        }
    }

    /// Everything the vendor's program is started with.
    fn arguments(&self) -> Vec<String> {
        let NewChild {
            name,
            session,
            parent,
            message,
        } = &self.child;
        let parent = parent.as_deref().unwrap_or("the Operator");
        let read = match message {
            Some(message) => format!("forge-broker read {}", message.conversation),
            None => "forge-broker instructions".to_owned(),
        };
        let mut arguments = self.request.arguments.clone();
        let own = [
            "--session-id",
            session,
            "--name",
            name,
            &format!(
                "You are the broker Agent {name}, spawned by {parent}. Run: forge-broker guide. \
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
    for (variable, value) in &request.forwarded {
        environment.insert(variable.variable().into(), value.clone().into());
    }
    environment.into()
}
