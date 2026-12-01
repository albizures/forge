use super::Operation;
use crate::{
    body::Body,
    identity::{Session, Vendor},
    reference::MessageRef,
};
use serde::{Deserialize, Serialize};

/// Starts an Agent. Not `Debug`, so that its arguments stay out of logs.
#[derive(Deserialize, Serialize)]
pub(crate) struct Spawn {
    /// The Spawn's UUID, the same on every attempt.
    pub(crate) id: String,
    pub(crate) parent: Parent,
    pub(crate) vendor: Vendor,
    /// The Child's Name, or else a generated one.
    pub(crate) name: Option<String>,
    /// Whether it takes that Name from the Agent that holds it, which is then Retired.
    pub(crate) replace: bool,
    pub(crate) directory: String,
    /// The vendor's own arguments.
    pub(crate) arguments: Vec<String>,
    pub(crate) account: Account,
    /// The `BROKER_SOCKET` of whoever spawns.
    pub(crate) broker_socket: Option<String>,
    pub(crate) herdr: String,
    pub(crate) workspace: String,
    pub(crate) instructions: Body,
}

/// Who commands a Spawn.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Parent {
    Agent {
        session: Session,
        /// Whether the Instructions are a Request.
        reply: bool,
    },
    Operator,
}

/// The vendor's account directory that a Child runs in.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Account {
    pub(crate) directory: String,
    /// Whether it is said in the environment, as it need not be for the vendor's own choice.
    pub(crate) said: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Spawned {
    pub(crate) name: String,
    /// The tab and the pane it was launched in, unless it is unknown whether they were opened.
    pub(crate) place: Option<Place>,
    /// The Instructions, if they are a Message.
    pub(crate) message: Option<MessageRef>,
    pub(crate) result: SpawnResult,
    /// Why it is uncertain, if it is.
    pub(crate) why: Option<Why>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Place {
    pub(crate) tab: String,
    pub(crate) pane: String,
}

/// What became of a Spawn.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SpawnResult {
    /// The chosen Session was seen.
    Started,
    /// It may run, and was not seen.
    Uncertain,
}

impl SpawnResult {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Uncertain => "uncertain",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Started, Self::Uncertain]
            .into_iter()
            .find(|result| result.as_str() == text)
    }
}

/// Why it is uncertain what became of a Spawn.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Why {
    /// herdr's answer to a launch did not arrive, or is none that the broker knows.
    Lost,
    /// herdr refused in a way that does not say that nothing was launched.
    Unclear,
    Blocked,
    /// herdr no longer has the agent, be it alone or with its tab.
    Gone,
    Idle,
    /// Its time passed without a sighting.
    Unseen,
    /// The daemon stopped midway, or could not go on.
    Interrupted,
}

impl Why {
    const ALL: [Self; 7] = [
        Self::Lost,
        Self::Unclear,
        Self::Blocked,
        Self::Gone,
        Self::Idle,
        Self::Unseen,
        Self::Interrupted,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Lost => "lost",
            Self::Unclear => "unclear",
            Self::Blocked => "blocked",
            Self::Gone => "gone",
            Self::Idle => "idle",
            Self::Unseen => "unseen",
            Self::Interrupted => "interrupted",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|why| why.as_str() == text)
    }

    /// What a person is told.
    pub(crate) fn told(self) -> &'static str {
        match self {
            Self::Lost => "an answer of herdr was lost",
            Self::Unclear => "herdr's refusal does not say that nothing was started",
            Self::Blocked => "herdr says that it is blocked, so it is probably at a dialog",
            Self::Gone => "its tab or agent disappeared",
            Self::Idle => "it is idle without the chosen Session, so it is probably at a dialog",
            Self::Unseen => "its Session was not seen",
            Self::Interrupted => "the daemon stopped midway",
        }
    }
}

impl Operation for Spawn {
    const PATH: &'static str = "/spawn";
    type Answer = Spawned;

    fn check_if_lost(&self) -> Option<String> {
        let check = match &self.name {
            Some(name) => format!("broker agents {name}; it shows this Spawn if there was one."),
            None => "broker agents; it lists your Children under PARENT.".to_owned(),
        };
        Some(format!("{check} Do this before spawning again."))
    }
}

/// Asks for what the Operator told the caller's Agent to do.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Instructions {
    pub(crate) session: Session,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Given {
    pub(crate) instructions: String,
    pub(crate) at: i64,
}

impl Operation for Instructions {
    const PATH: &'static str = "/instructions";
    type Answer = Given;
}
