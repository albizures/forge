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

/// Which Participant a Session wants to be.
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
    /// The Participant that the Session acted as until now, which has no current Session any more.
    pub(crate) left: Option<String>,
}

/// What registering did.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Change {
    /// Nothing, because the Session already had this Name.
    Already,
    /// Made a Participant under a free Name.
    New,
    /// Became an existing Participant, taking it from its current Session if it had one.
    Continued(Option<Previous>),
    /// Made a Participant under a Name whose Participant, with its current Session if it had one, is Retired.
    Replaced(Option<Previous>),
}

/// The Session that a Name was taken from.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Previous {
    pub(crate) session: String,
    pub(crate) last_seen: i64,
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
