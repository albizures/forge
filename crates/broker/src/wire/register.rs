use super::Operation;
use crate::identity::Session;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Register {
    pub(crate) session: Session,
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
    /// The row of the period that closed. Only the daemon knows it.
    #[serde(skip)]
    pub(crate) row: i64,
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

impl Operation for Register {
    const PATH: &'static str = "/register";
    type Answer = Registered;

    fn check_if_lost(&self) -> Option<String> {
        Some("run the same command again; if this one was done, it only prints your Name.".into())
    }
}
