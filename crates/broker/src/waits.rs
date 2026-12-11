//! Which Participants have a pending `wait`, and for what. Only memory knows; it proves no delivery.
use crate::reference::{ConversationRef, Reference};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

#[derive(Default)]
pub(crate) struct Waits(Mutex<Numbered>);

#[derive(Default)]
struct Numbered {
    last: u64,
    pending: BTreeMap<u64, Wait>,
}

struct Wait {
    /// The UUID of the Participant that waits.
    participant: String,
    targets: Vec<Reference>,
}

/// A wait that is pending until this is dropped.
pub(crate) struct Pending {
    waits: Arc<Waits>,
    number: u64,
}

impl Waits {
    pub(crate) fn begin(self: &Arc<Self>, participant: String, targets: Vec<Reference>) -> Pending {
        let mut waits = self.lock();
        waits.last += 1;
        let number = waits.last;
        waits.pending.insert(
            number,
            Wait {
                participant,
                targets,
            },
        );
        Pending {
            waits: Arc::clone(self),
            number,
        }
    }

    pub(crate) fn any(&self, participant: &str) -> bool {
        let waits = self.lock();
        waits
            .pending
            .values()
            .any(|wait| wait.participant == participant)
    }

    /// Whether a Message in this Conversation would end a wait of this Participant.
    pub(crate) fn cover(&self, participant: &str, conversation: ConversationRef) -> bool {
        let covers = |target: &Reference| match target {
            Reference::Conversation(target) => *target == conversation,
            Reference::Message(target) => target.conversation == conversation,
        };
        self.lock().pending.values().any(|wait| {
            wait.participant == participant
                && (wait.targets.is_empty() || wait.targets.iter().any(covers))
        })
    }

    fn lock(&self) -> MutexGuard<'_, Numbered> {
        // Whoever panicked, each entry is whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.waits.lock().pending.remove(&self.number);
    }
}
