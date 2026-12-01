use super::Operation;
use crate::{identity::Session, reference::ConversationRef};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Inbox {
    pub(crate) session: Session,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Listed {
    /// Whose Inbox this is.
    pub(crate) name: String,
    pub(crate) unread: Vec<UnreadConversation>,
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

impl Operation for Inbox {
    const PATH: &'static str = "/inbox";
    type Answer = Listed;
}
