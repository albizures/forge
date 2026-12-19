//! A Session's Notices. Asking for them and confirming them are two operations, so that a Notice
//! that its caller did not get to print is given again.
use super::{Operation, wait::Unread};
use crate::{identity::Session, reference::MessageRef};
use serde::{Deserialize, Serialize};

/// Asks which Messages a Session is due Notice of. Moves nothing.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Notices {
    /// The Session that is told, unless the caller holds an Identity Token, which says who it is
    /// instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    /// The vendor's Session that is told, of a caller who holds an Identity Token. It says nothing
    /// of who the caller is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) beside_token: Option<Session>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Due {
    /// The UUID of the Participant that the Session acts as.
    pub(crate) participant: String,
    /// All of them, in each Conversation the oldest first.
    pub(crate) messages: Vec<Unread>,
}

impl Operation for Notices {
    const PATH: &'static str = "/notices";
    type Answer = Due;
}

/// Moves a Session's Notice Positions forward to what it was told of.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct MarkNoticed {
    /// As in [`Notices`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    /// As in [`Notices`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) beside_token: Option<Session>,
    /// Whose Messages they were. The Session may act as another by now.
    pub(crate) participant: String,
    /// The last Message it was told of in each Conversation.
    pub(crate) through: Vec<MessageRef>,
}

impl Operation for MarkNoticed {
    const PATH: &'static str = "/mark-noticed";
    type Answer = ();
}
