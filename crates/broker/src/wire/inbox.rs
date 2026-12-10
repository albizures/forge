use super::{Operation, sighting::Sighting};
use crate::{
    identity::Session,
    reference::{ConversationRef, MessageRef},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Inbox {
    /// The caller's Session, unless it holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Listed {
    /// Whose Inbox this is.
    pub(crate) name: String,
    pub(crate) unread: Vec<UnreadConversation>,
    /// Requests it was sent that have no Reply, read or not, unless their sender is Retired.
    pub(crate) owed: Vec<OpenCall>,
    /// Its own Requests that have no Reply.
    pub(crate) awaited: Vec<OpenCall>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct UnreadConversation {
    pub(crate) conversation: ConversationRef,
    /// Who sent the first unread Message.
    pub(crate) sender: String,
    pub(crate) count: i64,
    /// How that Message begins.
    pub(crate) preview: String,
}

/// A Call that no Reply has settled, as one side of it sees it.
#[derive(Deserialize, Serialize)]
pub(crate) struct OpenCall {
    pub(crate) request: MessageRef,
    /// The Agent on the other side.
    pub(crate) other: String,
    pub(crate) other_retired: bool,
    /// What is known of whether that Agent's Session runs.
    pub(crate) sighting: Sighting,
    pub(crate) sent_at: i64,
    /// How the Request begins.
    pub(crate) preview: String,
    /// Whether the Request is yet to be read by its Recipient, if that is whose Inbox this is.
    pub(crate) unread: bool,
}

impl Operation for Inbox {
    const PATH: &'static str = "/inbox";
    type Answer = Listed;
}
