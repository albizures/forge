//! `c4`, a Conversation, and `c4.1`, the first Message in it.
use crate::{failure::Failure, paths::printable};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ConversationRef(pub(crate) i64);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct MessageRef {
    pub(crate) conversation: ConversationRef,
    pub(crate) number: i64,
}

impl fmt::Display for ConversationRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "c{}", self.0)
    }
}

impl fmt::Display for MessageRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}", self.conversation, self.number)
    }
}

/// Either of them.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reference {
    Conversation(ConversationRef),
    Message(MessageRef),
}

impl Reference {
    pub(crate) fn parse(text: &str) -> Result<Self, Failure> {
        Self::find(text).ok_or_else(|| {
            Failure::refused(format!(
                "{} is not a reference such as c4 or c4.1.",
                printable(text)
            ))
        })
    }

    /// Reads a reference in the one way it is written, if this is one.
    pub(crate) fn find(text: &str) -> Option<Self> {
        let number = |text: &str| -> Option<i64> {
            let number = text.parse().ok()?;
            (format!("{number}") == text && number >= 0).then_some(number)
        };
        let text = text.strip_prefix('c')?;
        Some(match text.split_once('.') {
            None => Self::Conversation(ConversationRef(number(text)?)),
            Some((conversation, message)) => Self::Message(MessageRef {
                conversation: ConversationRef(number(conversation)?),
                number: number(message)?,
            }),
        })
    }
}
