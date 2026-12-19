//! A wait. Unlike other operations, it is answered with a line of JSON per [`Event`], so that its
//! caller can tell a daemon that has nothing to report from one that is gone.
use crate::{
    call::{Kind, Outcome},
    failure::Failure,
    identity::Session,
    reference::{MessageRef, Reference},
};
use serde::{Deserialize, Serialize};

/// Changes nothing, so it can be sent again whenever its answer breaks off.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Wait {
    /// The caller's Session, unless it holds an Identity Token, which says who it is instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    /// Requests it sent and Conversations it takes part in, or nothing for any unread Message.
    pub(crate) targets: Vec<Reference>,
    /// How much of the caller's time is left.
    pub(crate) milliseconds: u64,
    /// The Participant that waits, once an earlier attempt was told. It must be the same until the end.
    pub(crate) participant: Option<String>,
}

impl Wait {
    pub(crate) const PATH: &'static str = "/wait";
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Event {
    /// It is waiting, as the Participant with this UUID. Said at once and repeated.
    Waiting { participant: String },
    /// The last one.
    Returned(Result<Waited, Failure>),
}

/// Why a wait returned. Every reason is found in one state of the database.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Waited {
    Arrived(Vec<Arrival>),
    Problems(Vec<Problem>),
    TimedOut {
        /// Of a wait with no target, problems of Requests it awaits.
        problems: Vec<Problem>,
        /// The Requests it waited on.
        awaited: Vec<Awaited>,
    },
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Arrival {
    /// A Request whose Reply the caller has already read.
    Settled {
        request: MessageRef,
        reply: MessageRef,
        outcome: Outcome,
    },
    Unread(Unread),
}

/// A Message that its Recipient has yet to read, without its Body.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Unread {
    pub(crate) message: MessageRef,
    pub(crate) kind: Kind,
    pub(crate) sender: String,
}

/// A Request that its Recipient cannot answer now.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Problem {
    pub(crate) request: MessageRef,
    pub(crate) recipient: String,
    pub(crate) what: WhatProblem,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WhatProblem {
    Retired {
        at: i64,
    },
    NoSession {
        /// The Participant that its last Session acts as now.
        acts_as: Option<String>,
    },
}

/// A Request that its Recipient may still answer.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Awaited {
    pub(crate) request: MessageRef,
    pub(crate) recipient: String,
    pub(crate) last_seen: i64,
}
