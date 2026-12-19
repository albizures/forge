use super::Operation;
use crate::{
    body::Body,
    call::Kind,
    identity::Session,
    reference::{ConversationRef, MessageRef},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub(crate) struct Send {
    /// The Message's UUID, the same on every attempt.
    pub(crate) id: String,
    /// The caller's Session, unless it holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    pub(crate) target: Target,
    /// Whether it asks for a Reply.
    pub(crate) request: bool,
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
    pub(crate) attention: Attention,
    /// What the sender has unread in this Conversation.
    pub(crate) unread: i64,
    /// For a new Conversation, those the two already shared.
    pub(crate) opened_beside: Option<Vec<ConversationRef>>,
}

/// Whether the Recipient was about to see a Message when it was stored.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Attention {
    /// No Session acted as it.
    NoSession,
    /// It had a pending wait that covers the Message.
    Waiting,
    /// It takes Notices and listens for one, which the Message ends.
    Listening,
    /// It takes Notices and does not listen. This is when it was last answered.
    Busy { last_checked: i64 },
    /// It has no wait for the Message and takes no Notices.
    NoNotices,
    /// An earlier attempt stored the Message, and nothing of this is remembered.
    Unknown,
}

impl Send {
    pub(crate) fn kind(&self) -> Kind {
        if self.request {
            Kind::Request
        } else {
            Kind::Message
        }
    }
}

impl Operation for Send {
    const PATH: &'static str = "/send";
    type Answer = Sent;

    fn check_if_lost(&self) -> Option<String> {
        Some(super::check_if_stored(&self.id, "sending"))
    }
}
