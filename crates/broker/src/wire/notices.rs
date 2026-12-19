//! A Session's Notices. Asking for them and confirming them are two operations, so that a Notice
//! that its caller did not get to print is given again.
use super::{Operation, wait::Unread};
use crate::{failure::Failure, identity::Session, paths::Env, reference::MessageRef};
use serde::{Deserialize, Serialize};

/// Who a request says its caller is, and which Session is told or asks.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Identity {
    /// The Session that is told, unless the caller holds an Identity Token, which says who it is
    /// instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<Session>,
    /// The vendor's Session that is told, of a caller who holds an Identity Token. It says nothing
    /// of who the caller is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) beside_token: Option<Session>,
}

impl Identity {
    /// Takes both from the environment, for a command whose hints depend on whether its Session
    /// takes Notices. Fails only without any identity.
    pub(crate) fn from_env(env: &Env) -> Result<Self, Failure> {
        Ok(Self {
            session: Session::unless_token(env)?,
            beside_token: Session::beside_token(env),
        })
    }
}

/// Asks which Messages a Session is due Notice of, and ends an older [`Listen`]. Moves nothing.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Notices {
    #[serde(flatten)]
    pub(crate) identity: Identity,
    /// When the command began, by [`clock::since_boot`](crate::clock::since_boot). The newest call
    /// for a Session owns its Notices, in whatever order calls reach a daemon that was away.
    pub(crate) begun: u64,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Due {
    /// The UUID of the Participant that the Session acts as.
    pub(crate) participant: String,
    /// All of them, in each Conversation the oldest first.
    pub(crate) messages: Vec<Unread>,
}

impl Operation for Notices {
    const PATH: &'static str = "/notices";
    type Answer = Due;
}

/// Moves a Session's Notice Positions forward to what it was told of.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct MarkNoticed {
    #[serde(flatten)]
    pub(crate) identity: Identity,
    /// Whose Messages they were. The Session may act as another by now.
    pub(crate) participant: String,
    /// The last Message it was told of in each Conversation.
    pub(crate) through: Vec<MessageRef>,
}

impl Operation for MarkNoticed {
    const PATH: &'static str = "/mark-noticed";
    type Answer = ();
}

/// Asks to be told as soon as a Notice is due. Like a wait it is answered with a line of JSON per
/// [`Listened`], moves nothing, and can be sent again whenever its answer breaks off.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Listen {
    #[serde(flatten)]
    pub(crate) identity: Identity,
    /// As in [`Notices`]. The same each time it is sent.
    pub(crate) begun: u64,
    /// How much of the caller's time is left, if it set a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) milliseconds: Option<u64>,
}

impl Listen {
    pub(crate) const PATH: &'static str = "/listen-for-notices";
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Listened {
    /// Nothing is due yet. Said at once and repeated.
    Listening,
    /// The last one.
    Returned(Result<Heard, Failure>),
}

/// Why listening ended.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Heard {
    /// Never with no Messages.
    Due(Due),
    TimedOut,
    /// By a newer call for the same Session, or by [`StopListening`].
    Ended,
}

/// Ends an older [`Listen`] of a Session, if there is one.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct StopListening {
    #[serde(flatten)]
    pub(crate) identity: Identity,
    /// As in [`Notices`].
    pub(crate) begun: u64,
}

impl Operation for StopListening {
    const PATH: &'static str = "/stop-listening-for-notices";
    type Answer = ();
}
