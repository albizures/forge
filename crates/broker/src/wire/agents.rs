use super::{
    Operation,
    sighting::{Route, Sighting},
};
use crate::identity::SessionKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Agents {
    pub(crate) name: Option<String>,
    /// Whether to list Retired Agents too.
    pub(crate) retired: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct AgentRow {
    pub(crate) name: String,
    pub(crate) vendor: SessionKind,
    pub(crate) directory: String,
    pub(crate) last_seen: i64,
    pub(crate) retired: Option<i64>,
    /// Whether a Session acts as it.
    pub(crate) has_session: bool,
    /// What was seen of that Session now, or is known if it was not.
    pub(crate) sighting: Sighting,
    /// Where that Session was seen last, be it now or earlier.
    pub(crate) route: Option<Route>,
    /// Whether it has a pending wait.
    pub(crate) waiting: bool,
    /// The Principal it is bound to, if a token holder registered it.
    #[serde(default)]
    pub(crate) principal: Option<String>,
    /// Its Session history, the latest first, if one Name was asked for.
    pub(crate) sessions: Vec<SessionRow>,
}

/// A period in which a Session acted as an Agent.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct SessionRow {
    pub(crate) session: String,
    pub(crate) vendor: SessionKind,
    pub(crate) directory: String,
    pub(crate) last_seen: i64,
    pub(crate) began: (i64, HowBegan),
    pub(crate) closed: Option<(i64, HowClosed)>,
}

/// How a Session began to act as an Agent. No Session begins by Spawn any more; older ones did.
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

/// How a Session stopped acting as an Agent.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HowClosed {
    /// Another Session took the Agent over.
    Displaced,
    /// The Session went on to act as another Agent.
    Moved,
    /// The Agent was Retired.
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

impl Operation for Agents {
    const PATH: &'static str = "/agents";
    type Answer = Vec<AgentRow>;
}
