use super::Operation;
use crate::{body::Body, call::Outcome, identity::Session, reference::MessageRef};
use serde::{Deserialize, Serialize};

/// Settles a Call.
#[derive(Deserialize, Serialize)]
pub(crate) struct Reply {
    /// The Message's UUID, the same on every attempt.
    pub(crate) id: String,
    pub(crate) session: Session,
    /// The Request it answers.
    pub(crate) request: MessageRef,
    pub(crate) outcome: Outcome,
    pub(crate) body: Body,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Replied {
    pub(crate) message: MessageRef,
    pub(crate) recipient: String,
    /// Whether a Session acted as the Recipient when this was stored.
    pub(crate) recipient_had_session: bool,
}

impl Operation for Reply {
    const PATH: &'static str = "/reply";
    type Answer = Replied;

    fn check_if_lost(&self) -> Option<String> {
        Some(super::check_if_stored(&self.id, "replying"))
    }
}
