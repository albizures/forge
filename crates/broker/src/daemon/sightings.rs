//! Asking herdr for Agents' Sessions, only ever because a command wants to know. No herdr fails a
//! command, and none is asked while the database is in use.
use super::Shared;
use crate::{
    clock,
    failure::Failure,
    herdr::{self, Shown, Unanswered},
    store::{Found, InPane, Look, Sought, Whom},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
    sync::mpsc,
    time::Duration,
};
use tokio::runtime::Handle;

/// Every agent in one herdr.
struct Listed {
    /// Before herdr was asked.
    asked: i64,
    agents: Vec<Shown>,
    /// After it answered.
    until: i64,
}

impl Shared {
    /// Looks these Agents' Sessions up once, and records and returns what herdr answered. Blocks.
    pub(super) fn check(&self, whom: &Whom<'_>) -> Vec<Look> {
        // What went wrong is logged, and leaves what was known before.
        let mut sought = self.store.sought(whom).unwrap_or_default();
        // Each once, so that one answer is one observation.
        sought.sort_by_key(|sought| sought.row);
        sought.dedup_by_key(|sought| sought.row);
        if sought.is_empty() {
            return Vec::new();
        }
        let answers = ask(&sought, self.limits.lookup);
        let looks: Vec<Look> = sought
            .into_iter()
            .filter_map(|sought| {
                let listed = answers.get(&sought.socket)?;
                Some(Look {
                    found: find(&sought, &listed.agents),
                    asked: listed.asked,
                    answered: listed.until,
                    sought,
                })
            })
            .collect();
        let _ = self.store.record(&looks, self.limits.absence);
        looks
    }
}

/// Asks every herdr that is concerned, all at once. One that gives no answer is left out.
fn ask(sought: &[Sought], limit: Duration) -> BTreeMap<String, Listed> {
    let sockets: BTreeSet<&str> = sought.iter().map(|sought| &*sought.socket).collect();
    let (answer, answers) = mpsc::channel();
    for socket in sockets {
        let (socket, answer) = (socket.to_owned(), answer.clone());
        // On the runtime, which drops it when the daemon stops.
        Handle::current().spawn(async move {
            match list(&socket, limit).await {
                Ok(Some(listed)) => {
                    // Fails only if nobody waits any more.
                    let _ = answer.send((socket, listed));
                }
                Ok(None) => {}
                Err(error) => tracing::error!(%error, "herdr's answer has no time"),
            }
        });
    }
    drop(answer);
    // Ends once every task has ended, as each does within the limit.
    answers.into_iter().collect()
}

/// Lists every agent in one herdr, if it answers.
async fn list(socket: &str, limit: Duration) -> Result<Option<Listed>, Failure> {
    let asked = clock::now()?;
    let listed = tokio::time::timeout(limit, herdr::agents(Path::new(socket)))
        .await
        .unwrap_or_else(|_| Err(Unanswered::Lost(io::ErrorKind::TimedOut.into())));
    match listed {
        Ok(agents) => Ok(Some(Listed {
            asked,
            agents,
            until: clock::now()?,
        })),
        Err(error) => {
            // Not its socket, which comes from an environment.
            tracing::info!(%error, "herdr");
            Ok(None)
        }
    }
}

fn find(sought: &Sought, agents: &[Shown]) -> Found {
    let mut matching = agents
        .iter()
        .filter(|agent| agent.is(sought.vendor, &sought.session));
    let Some(first) = matching.next() else {
        return Found::Absent;
    };
    let alone = matching.next().is_none();
    Found::Present(alone.then(|| InPane {
        pane: first.pane.clone(),
        state: first.state,
    }))
}
