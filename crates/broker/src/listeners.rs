//! Which Sessions take Notices, which of them have a `notices --wait` listening, and whose call is
//! the newest. Only memory knows. Apart from [`Waits`](crate::waits::Waits), since nobody chose to wait.
use crate::identity::{Session, SessionId, SessionKind};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::sync::oneshot;

/// Whose Notices a call is for: the Session that is told, with the one its caller acts through. They
/// differ beside an Identity Token, so that nobody ends a call of another Principal.
#[derive(Clone, Eq, Hash, PartialEq)]
pub(crate) struct Caller {
    acting: (SessionKind, SessionId),
    told: (SessionKind, SessionId),
}

impl Caller {
    pub(crate) fn new(acting: &Session, told: &Session) -> Self {
        let key = |session: &Session| (session.vendor, session.id.clone());
        Self {
            acting: key(acting),
            told: key(told),
        }
    }
}

#[derive(Default)]
pub(crate) struct Listeners(Mutex<Numbered>);

#[derive(Default)]
struct Numbered {
    last: u64,
    callers: HashMap<Caller, Calls>,
}

/// What is known of a Participant that takes Notices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Taking {
    Listening,
    /// None of its Sessions listens. This is when the last call was answered.
    Since(i64),
}

/// The calls of one caller for one Session.
struct Calls {
    /// When the newest began. Kept when it has ended, for an older one that comes back later.
    newest: u64,
    /// Tells the newest from the same call that lost its answer and asked again.
    number: u64,
    /// Dropped to end the newest, if it listens.
    listening: Option<oneshot::Sender<()>>,
    /// When a call was last answered. Without it the Session takes Notices only while it listens.
    answered: Option<i64>,
}

/// A call from when it began until this is dropped. Unless it was answered by then, it was cut off,
/// and its Session is forgotten. What becomes of it counts only while it is the newest.
pub(crate) struct Call {
    listeners: Arc<Listeners>,
    caller: Caller,
    number: u64,
    answered: Option<i64>,
}

/// A call that listens until this is dropped.
pub(crate) struct Listening {
    call: Call,
    end: oneshot::Receiver<()>,
}

impl Listeners {
    /// Begins to listen, and ends an older call. Returns nothing if a newer one came before. A call
    /// that lost its answer and asks again is no older than itself.
    pub(crate) fn listen(
        self: &Arc<Self>,
        caller: Caller,
        begun: u64,
        now: i64,
    ) -> Option<Listening> {
        let (listening, end) = oneshot::channel();
        let (number, is_newest) = self.newest(&caller, begun, Some(listening), now);
        is_newest.then(|| Listening {
            call: Call {
                listeners: Arc::clone(self),
                caller,
                number,
                answered: None,
            },
            end,
        })
    }

    /// Begins a call that does not listen, and ends an older one that does.
    pub(crate) fn ask(self: &Arc<Self>, caller: Caller, begun: u64, now: i64) -> Call {
        let (number, _) = self.newest(&caller, begun, None, now);
        Call {
            listeners: Arc::clone(self),
            caller,
            number,
            answered: None,
        }
    }

    /// Forgets a Session, and ends its call if one listens. A newer one that came before goes on.
    pub(crate) fn stop(self: &Arc<Self>, caller: Caller, begun: u64, now: i64) {
        // As a call that is never answered.
        drop(self.ask(caller, begun, now));
    }

    /// What is known of the Participant that this Session acts as.
    pub(crate) fn taking(&self, acting: &Session) -> Option<Taking> {
        let listeners = self.lock();
        let calls = || {
            let of_it =
                |caller: &Caller| caller.acting.0 == acting.vendor && caller.acting.1 == acting.id;
            listeners
                .callers
                .iter()
                .filter(move |(caller, _)| of_it(caller))
                .map(|(_, calls)| calls)
        };
        if calls().any(|calls| calls.listening.is_some()) {
            return Some(Taking::Listening);
        }
        calls()
            .filter_map(|calls| calls.answered)
            .max()
            .map(Taking::Since)
    }

    /// Whether this Session takes Notices, whatever others on its caller's token do.
    pub(crate) fn takes(&self, caller: &Caller) -> bool {
        let listeners = self.lock();
        let calls = listeners.callers.get(caller);
        calls.is_some_and(|calls| calls.listening.is_some() || calls.answered.is_some())
    }

    /// Puts this call in the place of an older one. Returns its number, and whether it is the newest.
    fn newest(
        &self,
        caller: &Caller,
        begun: u64,
        listening: Option<oneshot::Sender<()>>,
        now: i64,
    ) -> (u64, bool) {
        let mut listeners = self.lock();
        listeners.last += 1;
        let number = listeners.last;
        let older = listeners.callers.get(caller);
        if older.is_some_and(|calls| calls.newest > begun) {
            return (number, false);
        }
        let answered = older.and_then(|calls| match calls.listening {
            // This ends it, which is its answer.
            Some(_) => Some(now),
            None => calls.answered,
        });
        let calls = Calls {
            newest: begun,
            number,
            listening,
            answered,
        };
        listeners.callers.insert(caller.clone(), calls);
        (number, true)
    }

    fn lock(&self) -> MutexGuard<'_, Numbered> {
        // Whoever panicked, each entry is whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Call {
    /// Remembers that the broker answered it at this time, whatever the answer.
    pub(crate) fn answered(mut self, now: i64) {
        self.answered = Some(now);
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut listeners = self.listeners.lock();
        if let Some(calls) = listeners.callers.get_mut(&self.caller)
            && calls.number == self.number
        {
            calls.listening = None;
            calls.answered = self.answered;
        }
    }
}

impl Listening {
    /// Returns once another call has taken its place.
    pub(crate) async fn ended(&mut self) {
        // Nothing is ever sent: the other end is dropped.
        let _ = (&mut self.end).await;
    }

    pub(crate) fn answered(self, now: i64) {
        self.call.answered(now);
    }
}
