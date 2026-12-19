//! Listening for a Notice, for as long as it takes and through whatever becomes of the daemon.
use super::{Attempt, Client, runtime, unavailable};
use crate::{
    failure::{Failure, Word},
    wire::notices::{Heard, Listen, Listened},
};
use std::{os::fd::OwnedFd, time::Duration};
use tokio::{
    io::{Interest, unix::AsyncFd},
    time::Instant,
};

/// How listening ended.
pub(crate) enum Listening {
    Heard(Heard),
    /// The time was over, and the last daemon that was tried did not listen, for this reason.
    OutOfReach(Failure),
    /// Nobody could read a Notice any more.
    Unread,
}

impl Client {
    /// Returns once a Notice is due, or after this long if it has a limit, or once nobody could
    /// read the Notice, if this is the output it would go to.
    pub(crate) fn listen(
        &self,
        listen: Listen,
        time: Option<Duration>,
        output: Option<OwnedFd>,
    ) -> Result<Listening, Failure> {
        runtime()?.block_on(async {
            tokio::select! {
                heard = self.listen_on(listen, time) => heard,
                () = nobody_reads(output) => Ok(Listening::Unread),
            }
        })
    }

    /// Listens to one daemon after another.
    async fn listen_on(
        &self,
        mut listen: Listen,
        time: Option<Duration>,
    ) -> Result<Listening, Failure> {
        let deadline = time.map(|time| Instant::now() + time);
        loop {
            let failure = match self.listen_once(&mut listen, deadline).await {
                // The daemon is there and in trouble, which may pass.
                Ok(Err(failure))
                    if matches!(failure.word, Word::StorageError | Word::BrokerUnavailable) =>
                {
                    failure
                }
                Ok(heard) => return heard.map(Listening::Heard),
                Err(Attempt::Definite(failure)) => return Err(failure),
                Err(
                    attempt @ (Attempt::NotSent(_)
                    | Attempt::Lost
                    | Attempt::Silent
                    | Attempt::Foreign
                    | Attempt::Older(_)),
                ) => self.failed_attempt(attempt),
            };
            let now = Instant::now();
            if deadline.is_some_and(|deadline| now >= deadline) {
                return Ok(Listening::OutOfReach(failure));
            }
            let again = now + self.limits.again;
            tokio::time::sleep_until(deadline.map_or(again, |deadline| deadline.min(again))).await;
        }
    }

    /// Listens to one daemon until it answers or goes.
    async fn listen_once(
        &self,
        listen: &mut Listen,
        deadline: Option<Instant>,
    ) -> Result<Result<Heard, Failure>, Attempt> {
        listen.milliseconds = deadline.map(|deadline| {
            let left = deadline.saturating_duration_since(Instant::now());
            u64::try_from(left.as_millis()).unwrap_or(u64::MAX)
        });
        let body = serde_json::to_vec(listen)
            .map_err(|error| Attempt::Definite(unavailable(&error.to_string())))?;
        let over = deadline.map(|deadline| deadline + self.limits.grace);
        let silent_at = || {
            let silent_at = Instant::now() + self.limits.silence;
            over.map_or(silent_at, |over| silent_at.min(over))
        };
        let mut events = match self.events(Listen::PATH, body, silent_at()).await? {
            Ok(events) => events,
            Err(refused) => return Ok(Err(refused)),
        };
        loop {
            match events.next(silent_at()).await? {
                Listened::Listening => {}
                Listened::Returned(heard) => return Ok(heard),
            }
        }
    }
}

/// Returns once nobody holds the other end of this output: the reader of a pipe, or a socket's peer.
async fn nobody_reads(output: Option<OwnedFd>) {
    #[expect(
        deprecated,
        reason = "unsound only for what may not own its file, as an OwnedFd does; its successor is unsafe"
    )]
    let watch = |output| AsyncFd::with_interest(output, Interest::WRITABLE);
    // Fails for an output that cannot hang up, such as a file, which cannot be watched.
    if let Some(Ok(output)) = output.map(watch) {
        while let Ok(mut state) = output.writable().await {
            // Only a hang-up, and no peer that merely writes nothing more.
            if state.ready().is_write_closed() {
                return;
            }
            state.clear_ready();
        }
    }
    std::future::pending::<()>().await;
}
