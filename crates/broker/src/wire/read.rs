use super::{Hinted, Operation};
use crate::{
    call::Kind,
    identity::{Reader, Session},
    reference::{ConversationRef, MessageRef},
};
use serde::{Deserialize, Serialize};

/// How much one run prints, in bytes, unless a single Message is larger.
pub(crate) const PAGE: usize = 24 * 1024;

/// Asks for Messages. Moves nothing.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Read {
    /// Who reads, unless the caller holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reader: Option<Reader>,
    /// The vendor's Session of a caller who holds an Identity Token, as in
    /// [`Identity`](super::notices::Identity).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) beside_token: Option<Session>,
    pub(crate) what: What,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum What {
    /// What its reader has not been given yet.
    Unread(ConversationRef),
    /// A Conversation from this Message on, read or not.
    From(MessageRef),
    /// One Message.
    Message(MessageRef),
    /// The Message with this UUID, for a sender who was not told its reference.
    Stored(String),
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Page {
    /// The first of what was asked for, and no fewer than fill a page.
    pub(crate) messages: Vec<Message>,
    /// How many were asked for, with those left out here.
    pub(crate) total: usize,
    /// The Requests in this Conversation that the reader has yet to answer, unless only one
    /// Message was asked for.
    pub(crate) owed: Vec<MessageRef>,
    /// How many Messages of this Conversation the reader has unread, unless it is the Operator.
    /// Missing from an older daemon's answer.
    #[serde(default)]
    pub(crate) unread: usize,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Message {
    pub(crate) reference: MessageRef,
    pub(crate) kind: Kind,
    pub(crate) sender: String,
    pub(crate) sent_at: i64,
    pub(crate) body: String,
}

impl Operation for Read {
    const PATH: &'static str = "/read";
    type Answer = Hinted<Page>;
}

/// Moves the reader's Read Position forward to a Message it has printed.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct MarkRead {
    /// The caller's Session, unless it holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    pub(crate) through: MessageRef,
}

impl Operation for MarkRead {
    const PATH: &'static str = "/mark-read";
    type Answer = ();

    fn check_if_lost(&self) -> Option<String> {
        Some(format!(
            "forge-broker read {}; it prints again what is not marked read.",
            self.through.conversation
        ))
    }
}
