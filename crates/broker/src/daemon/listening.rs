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
    identity::Session,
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
        acting: Session,
        told: Session,
    ) -> Result<Due, Failure> {
        let caller = Caller::new(&acting, &told);
        // Before it looks, so that an older one that still listens gives no Notice of the same. One
        // that has its answer listens no more, and until it confirms it, this call finds the same due:
        // that Notice is then given twice, which is better than not at all.
        let call = self.listeners.ask(caller, request.begun, clock::now()?);
        let due = self
            .on_store(move |store| store.notices(&acting, &told))
            .await;
        call.answered(clock::now()?);
        due
    }
}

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
            let heard = self
                .listening(&request, &acting, &told, token.as_deref(), &teller)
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
        acting: &Session,
        told: &Session,
        token: Option<&str>,
        teller: &Teller,
    ) -> Result<Heard, Failure> {
        let caller = Caller::new(acting, told);
        let listeners = &self.shared.listeners;
        let Some(mut listening) = listeners.listen(caller, request.begun, clock::now()?) else {
            return Ok(Heard::Ended);
        };
        let heard = tokio::select! {
            biased;
            () = listening.ended() => Ok(Heard::Ended),
            heard = self.until_due(request, acting, told, token, teller) => heard,
        };
        listening.answered(clock::now()?);
        heard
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
