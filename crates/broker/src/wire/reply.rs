use super::{Operation, send::Attention, sighting::Sighting};
use crate::{body::Body, call::Outcome, identity::Session, reference::MessageRef};
use serde::{Deserialize, Serialize};

/// Settles a Call.
#[derive(Deserialize, Serialize)]
pub(crate) struct Reply {
    /// The Message's UUID, the same on every attempt.
    pub(crate) id: String,
    /// The caller's Session, unless it holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    /// The Request it answers.
    pub(crate) request: MessageRef,
    pub(crate) outcome: Outcome,
    pub(crate) body: Body,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Replied {
    pub(crate) message: MessageRef,
    pub(crate) recipient: String,
    pub(crate) attention: Attention,
    /// What is known of whether the Recipient's Session runs.
    pub(crate) sighting: Sighting,
}

impl Operation for Reply {
    const PATH: &'static str = "/reply";
    type Answer = Replied;

    fn check_if_lost(&self) -> Option<String> {
        Some(super::check_if_stored(&self.id, "replying"))
    }
}
