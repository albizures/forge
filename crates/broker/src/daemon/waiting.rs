//! Pending waits. They live here only, for as long as their callers stay connected.
use super::{
    Shared,
    events::{self, Teller},
};
use crate::{
    failure::Failure,
    identity::Session,
    wire::wait::{Event, Wait, Waited},
};
use axum::response::Response;
use std::{sync::Arc, time::Duration};
use tokio::{sync::watch, time::Instant};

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
    /// The wait acts through this Session, whichever source it came from.
    pub(super) fn answer(self, request: Wait, session: Session) -> Response {
        events::answer(self.stopping.clone(), move |teller| async move {
            let returned = self.pending(&request, &session, &teller).await;
            if let Err(failure) = &returned {
                tracing::info!(operation = Wait::PATH, result = failure.word.text());
            }
            Event::Returned(returned)
        })
    }

    async fn pending(
        &self,
        request: &Wait,
        session: &Session,
        teller: &Teller,
    ) -> Result<Waited, Failure> {
        let deadline = Instant::now() + Duration::from_millis(request.milliseconds);
        let Wait { targets, .. } = request;
        let participant = if let Some(participant) = &request.participant {
            participant.clone()
        } else {
            let (session, targets) = (session.clone(), targets.clone());
            self.shared
                .on_store(move |store| store.begin_waiting(&session, &targets))
                .await?
        };
        let waiting = Event::Waiting {
            participant: participant.clone(),
        };
        // Before anyone else knows, so that the caller goes on as this Participant whatever comes next.
        teller.tell(&waiting);
        let _pending = Arc::clone(&self.shared.waits).begin(participant.clone(), targets.clone());
        // From before the first look, so that nothing falls between looking and waiting.
        let mut changes = self.shared.store.changes();
        loop {
            changes.mark_unchanged();
            let now = Instant::now();
            let over = now >= deadline;
            let (session, targets, waiter) =
                (session.clone(), targets.clone(), participant.clone());
            let found = self
                .shared
                .on_store(move |store| store.look(&session, &waiter, &targets, over))
                .await?;
            if let Some(waited) = found {
                return Ok(waited);
            }
            teller.tell(&waiting);
            let wake = deadline.min(now + self.sign);
            tokio::select! {
                _ = changes.changed() => {}
                () = tokio::time::sleep_until(wake) => {}
            }
        }
    }
}
