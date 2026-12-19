//! Waiting on a daemon, or on several one after another.
use super::{Attempt, Client, RETRY, runtime, unavailable};
use crate::{
    failure::Failure,
    wire::wait::{Event, Wait, Waited},
};
use std::time::Duration;
use tokio::time::Instant;

impl Client {
    /// Waits for this long, again and again if daemons come and go meanwhile.
    pub(crate) fn wait(&self, mut wait: Wait, time: Duration) -> Result<Waited, Failure> {
        runtime()?.block_on(async {
            let started = Instant::now();
            let deadline = started + time;
            let mut heard = started;
            loop {
                let reason = match self.wait_once(&mut wait, deadline, &mut heard).await {
                    Ok(returned) => return returned,
                    Err(Attempt::Definite(failure) | Attempt::Older(failure)) => {
                        return Err(failure);
                    }
                    Err(Attempt::Foreign) => {
                        return Err(unavailable("what answered is not a broker daemon."));
                    }
                    Err(Attempt::NotSent(reason)) => reason,
                    Err(Attempt::Lost | Attempt::Silent) => None,
                };
                let now = Instant::now();
                let silent_at = heard + self.limits.silence;
                if now >= silent_at {
                    return Err(self.no_answer(self.limits.silence, reason));
                }
                if now >= deadline {
                    return Err(unavailable(&format!(
                        "no answer on {} when the time to wait was over.",
                        self.shown_socket
                    )));
                }
                tokio::time::sleep_until((now + RETRY).min(silent_at).min(deadline)).await;
            }
        })
    }

    /// Waits on one daemon until it ends the wait or goes, and says when it was last heard.
    async fn wait_once(
        &self,
        wait: &mut Wait,
        deadline: Instant,
        heard: &mut Instant,
    ) -> Result<Result<Waited, Failure>, Attempt> {
        let left = deadline.saturating_duration_since(Instant::now());
        wait.milliseconds = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
        let body = serde_json::to_vec(&wait)
            .map_err(|error| Attempt::Definite(unavailable(&error.to_string())))?;
        let silence = self.limits.silence;
        let mut events = match self.events(Wait::PATH, body, *heard + silence).await? {
            Ok(events) => events,
            Err(refused) => return Ok(Err(refused)),
        };
        let mut told = false;
        loop {
            let event = events.next(*heard + silence).await;
            if told && matches!(event, Err(Attempt::Lost)) {
                // Until now it was there.
                *heard = Instant::now();
            }
            match event? {
                Event::Waiting { participant } => wait.participant = Some(participant),
                Event::Returned(result) => return Ok(result),
            }
            *heard = Instant::now();
            told = true;
        }
    }
}
