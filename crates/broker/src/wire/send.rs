use super::Operation;
use crate::{
    body::Body,
    identity::Session,
    reference::{ConversationRef, MessageRef},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub(crate) struct Send {
    /// The Message's UUID, the same on every attempt.
    pub(crate) id: String,
    pub(crate) session: Session,
    pub(crate) target: Target,
    pub(crate) body: Body,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Target {
    /// The holder of this Name, in a new Conversation.
    Name(String),
    /// The other Participant of this Conversation.
    Conversation(ConversationRef),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Sent {
    pub(crate) message: MessageRef,
    pub(crate) recipient: String,
    /// What the sender has unread in this Conversation.
    pub(crate) unread: i64,
    /// For a new Conversation, those the two already shared.
    pub(crate) opened_beside: Option<Vec<ConversationRef>>,
}

impl Operation for Send {
    const PATH: &'static str = "/send";
    type Answer = Sent;

    fn check_if_lost(&self) -> Option<String> {
        Some(format!(
            "broker read {}; it prints the Message if it was stored. Do this before sending again.",
            self.id
        ))
    }
}
