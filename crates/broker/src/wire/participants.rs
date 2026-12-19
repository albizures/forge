use super::Operation;
use crate::identity::SessionKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Participants {
    pub(crate) name: Option<String>,
    /// Whether to list Retired Participants too.
    pub(crate) retired: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ParticipantRow {
    pub(crate) name: String,
    pub(crate) vendor: SessionKind,
    pub(crate) directory: String,
    pub(crate) last_seen: i64,
    pub(crate) retired: Option<i64>,
    /// Whether a Session acts as it.
    pub(crate) has_session: bool,
    /// Whether it has a pending wait.
    pub(crate) waiting: bool,
    /// Whether a Session that acts as it takes Notices, listening for them or not.
    pub(crate) takes_notices: bool,
    /// The Principal it is bound to, if a token holder registered it.
    #[serde(default)]
    pub(crate) principal: Option<String>,
    /// Its Session history, the latest first, if one Name was asked for.
    pub(crate) sessions: Vec<SessionRow>,
}

/// A period in which a Session acted as a Participant.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct SessionRow {
    pub(crate) session: String,
    pub(crate) vendor: SessionKind,
    pub(crate) directory: String,
    pub(crate) last_seen: i64,
    pub(crate) began: (i64, HowBegan),
    pub(crate) closed: Option<(i64, HowClosed)>,
}

/// How a Session began to act as a Participant. No Session begins by Spawn any more; older ones did.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HowBegan {
    Register,
    Continue,
    Replace,
    Spawn,
}

impl HowBegan {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::Continue => "continue",
            Self::Replace => "replace",
            Self::Spawn => "spawn",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Register, Self::Continue, Self::Replace, Self::Spawn]
            .into_iter()
            .find(|how| how.as_str() == text)
    }
}

/// How a Session stopped acting as a Participant.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HowClosed {
    /// Another Session took the Participant over.
    Displaced,
    /// The Session went on to act as another Participant.
    Moved,
    /// The Participant was Retired.
    Retired,
}

impl HowClosed {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Displaced => "displaced",
            Self::Moved => "moved",
            Self::Retired => "retired",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Displaced, Self::Moved, Self::Retired]
            .into_iter()
            .find(|how| how.as_str() == text)
    }
}

impl Operation for Participants {
    const PATH: &'static str = "/participants";
    type Answer = Vec<ParticipantRow>;
}
