//! What is known from herdr of an Agent's current Session.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sighting {
    /// Nothing, or not whether it runs.
    Unknown,
    /// herdr showed it at this time, and said this of it, unless it showed it in several panes.
    Seen { at: i64, state: Option<State> },
    /// herdr showed it before, and then no more.
    NotFound { since: i64 },
    /// It was observed to stop, after it was last seen at this time.
    Ended { last_seen: i64 },
}

/// What herdr says of an agent. Nothing it says is evidence of Ended.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Idle,
    Working,
    Blocked,
    Done,
    /// This is herdr's own word.
    Unknown,
    /// herdr said a word that this broker does not know.
    Unrecognized,
}

impl State {
    const ALL: [Self; 6] = [
        Self::Idle,
        Self::Working,
        Self::Blocked,
        Self::Done,
        Self::Unknown,
        Self::Unrecognized,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Done => "done",
            Self::Unknown => "unknown",
            Self::Unrecognized => "unrecognized",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// Reads herdr's word.
    pub(crate) fn said(word: &str) -> Self {
        Self::parse(word).unwrap_or(Self::Unrecognized)
    }
}

/// Where a Session was last seen in herdr.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Route {
    /// herdr's socket.
    pub(crate) socket: String,
    /// The pane, if it was only one.
    pub(crate) pane: Option<String>,
    pub(crate) at: i64,
}
