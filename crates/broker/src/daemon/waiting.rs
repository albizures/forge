//! Pending waits. They live here only, for as long as their callers stay connected.
use super::Shared;
use crate::{
    failure::{Failure, Word},
    store::Store,
    wire::wait::{Event, Wait, Waited},
};
use axum::{
    body::{Body, Bytes, HttpBody},
    response::{IntoResponse, Response},
};
use hyper::body::Frame;
use std::{
    convert::Infallible,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

/// What every wait needs.
#[derive(Clone)]
pub(super) struct Waiting {
    pub(super) shared: Arc<Shared>,
    /// How often a caller is told that its wait is pending.
    pub(super) sign: Duration,
    /// Closes when the daemon stops.
    pub(super) stopping: watch::Receiver<()>,
}

impl Waiting {
    /// Answers with events until the wait ends, its caller goes or the daemon stops.
    pub(super) fn answer(self, request: Wait) -> Response {
        let (events, body) = mpsc::channel(1);
        let mut stopping = self.stopping.clone();
        tokio::spawn(async move {
            let ended = tokio::select! {
                ended = self.pending(&request, &events) => ended,
                () = events.closed() => return,
                // The answer breaks off, and the caller asks the next daemon.
                _ = stopping.changed() => return,
            };
            if let Err(failure) = &ended {
                tracing::info!(operation = Wait::PATH, result = failure.word.text());
            }
            if let Ok(line) = line(&Event::Ended(ended)) {
                tokio::select! {
                    // Fails only if the caller has gone.
                    _ = events.send(line) => {}
                    _ = stopping.changed() => {}
                }
            }
        });
        Body::new(Events(body)).into_response()
    }

    async fn pending(
        &self,
        request: &Wait,
        events: &mpsc::Sender<Bytes>,
    ) -> Result<Waited, Failure> {
        let deadline = Instant::now() + Duration::from_millis(request.milliseconds);
        let Wait {
            session, targets, ..
        } = request;
        let agent = if let Some(agent) = &request.agent {
            agent.clone()
        } else {
            let (session, targets) = (session.clone(), targets.clone());
            self.ask(move |store| store.begin_waiting(&session, &targets))
                .await?
        };
        let tell = || {
            let waiting = Event::Waiting {
                agent: agent.clone(),
            };
            if let Ok(line) = line(&waiting) {
                // Full only if the caller has yet to take the last one, which says the same.
                let _ = events.try_send(line);
            }
        };
        // Before anyone else knows, so that the caller goes on as this Agent whatever comes next.
        tell();
        let _pending = Arc::clone(&self.shared.waits).begin(agent.clone(), targets.clone());
        // From before the first look, so that nothing falls between looking and waiting.
        let mut changes = self.shared.store.changes();
        loop {
            changes.mark_unchanged();
            let now = Instant::now();
            let over = now >= deadline;
            let (session, targets, waiter) = (session.clone(), targets.clone(), agent.clone());
            let found = self
                .ask(move |store| store.look(&session, &waiter, &targets, over))
                .await?;
            if let Some(waited) = found {
                return Ok(waited);
            }
            tell();
            tokio::select! {
                _ = changes.changed() => {}
                () = tokio::time::sleep_until(deadline.min(now + self.sign)) => {}
            }
        }
    }

    async fn ask<T: Send + 'static>(
        &self,
        what: impl FnOnce(&Store) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let shared = Arc::clone(&self.shared);
        tokio::task::spawn_blocking(move || what(&shared.store))
            .await
            .unwrap_or_else(|error| {
                tracing::error!(operation = Wait::PATH, %error, "a command did not finish");
                Err(Failure::new(
                    Word::BrokerUnavailable,
                    "the daemon failed while doing this.",
                ))
            })
    }
}

fn line(event: &Event) -> Result<Bytes, serde_json::Error> {
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    Ok(line.into())
}

/// Lines as they come. Dropped when the connection closes.
struct Events(mpsc::Receiver<Bytes>);

impl HttpBody for Events {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(context)
            .map(|line| line.map(|line| Ok(Frame::data(line))))
    }
}
