//! What is known from herdr of an Agent's current Session.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sighting {
    /// Nothing, or not whether it runs.
    Unknown,
    /// herdr showed it at this time, and said this of it.
    Seen { at: i64, state: String },
    /// herdr showed it before, and then no more.
    NotFound { since: i64 },
    /// It was observed to stop, after it was last seen at this time.
    Ended { last_seen: i64 },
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
