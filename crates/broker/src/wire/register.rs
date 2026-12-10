use super::Operation;
use crate::identity::Session;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Register {
    /// The registration's UUID, the same on every attempt.
    pub(crate) id: String,
    /// The caller's Session, unless it holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    pub(crate) directory: String,
    pub(crate) wanted: Wanted,
}

/// Which Agent a Session wants to be.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Wanted {
    /// A new one with this Name, or a generated one.
    New(Option<String>),
    /// The one that holds this Name.
    Continue(String),
    /// A new one that takes this Name from the one that holds it, which is Retired.
    Replace(String),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Registered {
    pub(crate) name: String,
    pub(crate) change: Change,
    /// The Agent that the Session acted as until now, which has no current Session any more.
    pub(crate) left: Option<String>,
}

/// What registering did.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Change {
    /// Nothing, because the Session already had this Name.
    Already,
    /// Made an Agent under a free Name.
    New,
    /// Became an existing Agent, taking it from its current Session if it had one.
    Continued(Option<Previous>),
    /// Made an Agent under a Name whose Agent, with its current Session if it had one, is Retired.
    Replaced(Option<Previous>),
}

/// The Session that a Name was taken from.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Previous {
    pub(crate) session: String,
    pub(crate) last_seen: i64,
    pub(crate) running: Running,
}

impl Change {
    /// The Session that lost its Name, if one did.
    pub(crate) fn previous(&self) -> Option<&Previous> {
        match self {
            Self::Already | Self::New => None,
            Self::Continued(previous) | Self::Replaced(previous) => previous.as_ref(),
        }
    }

    pub(crate) fn previous_mut(&mut self) -> Option<&mut Previous> {
        match self {
            Self::Already | Self::New => None,
            Self::Continued(previous) | Self::Replaced(previous) => previous.as_mut(),
        }
    }
}

/// Whether a Session that lost its Name appears to run.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Running {
    Unknown,
    /// herdr shows it.
    Shown,
    /// herdr showed it before, and shows it no more.
    NotFound,
}

impl Running {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Shown => "shown",
            Self::NotFound => "not_found",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Unknown, Self::Shown, Self::NotFound]
            .into_iter()
            .find(|running| running.as_str() == text)
    }
}

impl Operation for Register {
    const PATH: &'static str = "/register";
    type Answer = Registered;

    fn check_if_lost(&self) -> Option<String> {
        Some(
            "forge-broker inbox; it says who you are now. Do this before registering again.".into(),
        )
    }
}
