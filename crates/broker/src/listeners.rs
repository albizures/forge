//! Which Sessions have a `notices --wait` listening, and whose call is the newest. Only memory
//! knows. Apart from [`Waits`](crate::waits::Waits), since nobody chose to wait.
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
pub(crate) struct Listeners(Mutex<HashMap<Caller, Calls>>);

/// The calls of one caller for one Session.
struct Calls {
    /// When the newest began. Kept when it has ended, for an older one that comes back later.
    newest: u64,
    /// Dropped to end the newest, if it listens.
    listening: Option<oneshot::Sender<()>>,
}

/// A call that listens until this is dropped.
pub(crate) struct Listening {
    listeners: Arc<Listeners>,
    caller: Caller,
    end: oneshot::Receiver<()>,
}

impl Listeners {
    /// Begins to listen, and ends an older call. Returns nothing if a newer one came before. A call
    /// that lost its answer and asks again is no older than itself.
    pub(crate) fn begin(self: &Arc<Self>, caller: Caller, begun: u64) -> Option<Listening> {
        let (listening, end) = oneshot::channel();
        self.newest(caller.clone(), begun, Some(listening))
            .then(|| Listening {
                listeners: Arc::clone(self),
                caller,
                end,
            })
    }

    /// Ends an older call, if one listens.
    pub(crate) fn end(&self, caller: Caller, begun: u64) {
        self.newest(caller, begun, None);
    }

    /// Puts this call in the place of an older one, and returns whether it is the newest.
    fn newest(&self, caller: Caller, begun: u64, listening: Option<oneshot::Sender<()>>) -> bool {
        let mut listeners = self.lock();
        let is_newest = listeners
            .get(&caller)
            .is_none_or(|calls| calls.newest <= begun);
        if is_newest {
            let calls = Calls {
                newest: begun,
                listening,
            };
            listeners.insert(caller, calls);
        }
        is_newest
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<Caller, Calls>> {
        // Whoever panicked, each entry is whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Listening {
    /// Returns once another call has taken its place.
    pub(crate) async fn ended(&mut self) {
        // Nothing is ever sent: the other end is dropped.
        let _ = (&mut self.end).await;
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let mut listeners = self.listeners.lock();
        if let Some(calls) = listeners.get_mut(&self.caller) {
            // Its own has this receiver, which is closed now. A newer one's is open.
            self.end.close();
            calls.listening.take_if(|listening| listening.is_closed());
        }
    }
}
