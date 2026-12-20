//! Asking for Notices, and pending `notices --wait`. Those are no waits: nobody is told that the
//! Participant waits.
use super::{
    Shared,
    events::{self, Teller},
    tokens,
    waiting::Waiting,
};
use crate::{
    clock,
    failure::{Failure, Word},
    listeners::Caller,
    wire::notices::{Due, Heard, Listen, Listened, Notices},
};
use axum::response::Response;
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

impl Shared {
    /// Finds what is due, and ends an older call that listens. Dropped unfinished if its caller goes.
    pub(super) async fn notices(
        self: &Arc<Self>,
        request: Notices,
        caller: Caller,
    ) -> Result<Due, Failure> {
        // Before it looks, so that an older one that still listens gives no Notice of the same. One
        // that has its answer listens no more, and until it confirms it, this call finds the same due:
        // that Notice is then given twice, which is better than not at all.
        let call = self
            .listeners
            .ask(caller.clone(), request.begun, clock::now()?);
        let due = self.on_store(move |store| store.notices(&caller)).await;
        call.answered(clock::now()?);
        due
    }
}

impl Waiting {
    /// Answers with events until a Notice is due to the Session that is told, as whichever
    /// Participant the acting one is by then. The token is the caller's, if it has one.
    pub(super) fn listen(self, request: Listen, caller: Caller, token: Option<String>) -> Response {
        events::answer(self.stopping.clone(), move |teller| async move {
            let heard = self
                .listening(&request, &caller, token.as_deref(), &teller)
                .await;
            if let Err(failure) = &heard {
                tracing::info!(operation = Listen::PATH, result = failure.word.text());
            }
            Listened::Returned(heard)
        })
    }

    async fn listening(
        &self,
        request: &Listen,
        caller: &Caller,
        token: Option<&str>,
        teller: &Teller,
    ) -> Result<Heard, Failure> {
        let listeners = &self.shared.listeners;
        let Some(mut listening) = listeners.listen(caller.clone(), request.begun, clock::now()?)
        else {
            return Ok(Heard::Ended);
        };
        let heard = tokio::select! {
            biased;
            () = listening.ended() => Ok(Heard::Ended),
            heard = self.until_due(request, caller, token, teller) => heard,
        };
        listening.answered(clock::now()?);
        heard
    }

    async fn until_due(
        &self,
        request: &Listen,
        caller: &Caller,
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
            if let Some(due) = self.look(caller, token).await? {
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
    async fn look(&self, caller: &Caller, token: Option<&str>) -> Result<Option<Due>, Failure> {
        let (caller, token) = (caller.clone(), token.map(str::to_owned));
        let found = self
            .shared
            .on_store(move |store| {
                if let Some(token) = token {
                    tokens::check_token(store, &token)?;
                }
                store.notices(&caller)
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
