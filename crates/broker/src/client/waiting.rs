//! Waiting on a daemon, or on several one after another.
use super::{Attempt, Client, RETRY, runtime, unavailable};
use crate::{
    failure::Failure,
    wire::wait::{Event, Wait, Waited},
};
use http_body_util::BodyExt;
use hyper::body::Bytes;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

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
                    Err(Attempt::Definite(failure)) => return Err(failure),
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
        let mut connection = self.connect(Wait::PATH, Bytes::from(body)).await?;
        let silence = self.limits.silence;
        let response = timeout_at(*heard + silence, connection.response())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(Attempt::Lost)?;
        self.check_protocol(response.headers())?;
        if !response.status().is_success() {
            // Refused before the wait began, as the token layer refuses: a failure, not events.
            let body = timeout_at(*heard + silence, response.into_body().collect())
                .await
                .ok()
                .and_then(Result::ok)
                .ok_or(Attempt::Lost)?;
            return serde_json::from_slice(&body.to_bytes())
                .map(Err)
                .map_err(|_| Attempt::Foreign);
        }
        let mut events = response.into_body();
        let mut unfinished = Vec::new();
        let mut told = false;
        loop {
            let frame = timeout_at(*heard + silence, events.frame())
                .await
                .map_err(|_| Attempt::Lost)?;
            let Some(Ok(frame)) = frame else {
                // Until now it was there.
                if told {
                    *heard = Instant::now();
                }
                return Err(Attempt::Lost);
            };
            unfinished.extend_from_slice(frame.data_ref().unwrap_or(&Bytes::new()));
            while let Some(end) = unfinished.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = unfinished.drain(..=end).collect();
                match serde_json::from_slice(&line).map_err(|_| Attempt::Foreign)? {
                    Event::Waiting { participant } => wait.participant = Some(participant),
                    Event::Returned(result) => return Ok(result),
                }
                *heard = Instant::now();
                told = true;
            }
        }
    }
}
