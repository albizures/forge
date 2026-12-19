//! Pending `notices --wait`. They are no waits: nobody is told that the Participant waits.
use super::{
    events::{self, Teller},
    tokens,
    waiting::Waiting,
};
use crate::{
    failure::{Failure, Word},
    identity::Session,
    listeners::Caller,
    wire::notices::{Due, Heard, Listen, Listened},
};
use axum::response::Response;
use std::time::Duration;
use tokio::time::Instant;

impl Waiting {
    /// Answers with events until a Notice is due to the Session that is told, as whichever
    /// Participant the acting one is by then.
    pub(super) fn listen(
        self,
        request: Listen,
        acting: Session,
        told: Session,
        token: Option<String>,
    ) -> Response {
        events::answer(self.stopping.clone(), move |teller| async move {
            let caller = Caller::new(&acting, &told);
            let listeners = &self.shared.listeners;
            let heard = match listeners.begin(caller, request.begun) {
                Some(mut listening) => tokio::select! {
                    biased;
                    () = listening.ended() => Ok(Heard::Ended),
                    heard = self.until_due(&request, &acting, &told, token.as_deref(), &teller) => heard,
                },
                None => Ok(Heard::Ended),
            };
            if let Err(failure) = &heard {
                tracing::info!(operation = Listen::PATH, result = failure.word.text());
            }
            Listened::Returned(heard)
        })
    }

    async fn until_due(
        &self,
        request: &Listen,
        acting: &Session,
        told: &Session,
        token: Option<&str>,
        teller: &Teller,
    ) -> Result<Heard, Failure> {
        let deadline = request
            .milliseconds
            .map(|left| Instant::now() + Duration::from_millis(left));
        // From before the first look, so that nothing falls between looking and waiting.
        let mut changes = self.shared.store.changes();
        loop {
            changes.mark_unchanged();
            let now = Instant::now();
            if let Some(due) = self.look(acting, told, token).await? {
                return Ok(Heard::Due(due));
            }
            if deadline.is_some_and(|deadline| now >= deadline) {
                return Ok(Heard::TimedOut);
            }
            teller.tell(&Listened::Listening);
            let sign = now + self.sign;
            let wake = deadline.map_or(sign, |deadline| deadline.min(sign));
            tokio::select! {
                _ = changes.changed() => {}
                () = tokio::time::sleep_until(wake) => {}
            }
        }
    }

    /// Looks whether a Notice is due. None is to a Session that acts as nobody, which may yet
    /// register. A token may be refused by now, as once its Participant is Retired.
    async fn look(
        &self,
        acting: &Session,
        told: &Session,
        token: Option<&str>,
    ) -> Result<Option<Due>, Failure> {
        let (acting, told, token) = (acting.clone(), told.clone(), token.map(str::to_owned));
        let found = self
            .shared
            .on_store(move |store| {
                if let Some(token) = token {
                    tokens::check_token(store, &token)?;
                }
                store.notices(&acting, &told)
            })
            .await;
        match found {
            Ok(due) => Ok(Some(due).filter(|due| !due.messages.is_empty())),
            Err(failure) if matches!(failure.word, Word::NotRegistered | Word::Displaced) => {
                Ok(None)
            }
            Err(failure) => Err(failure),
        }
    }
}
