//! Starts: reserving one, recording where its Agent runs and what became of it, and reading them
//! back.
use super::Operation;
use crate::kind::{Kind, Terminal};
use serde::{Deserialize, Serialize};

/// Where a Start stands.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum State {
    Reserved,
    Started,
    Uncertain,
    Failed,
    Stopped,
    Ended,
}

impl State {
    const ALL: [Self; 6] = [
        Self::Reserved,
        Self::Started,
        Self::Uncertain,
        Self::Failed,
        Self::Stopped,
        Self::Ended,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Reserved => "reserved",
            Self::Started => "started",
            Self::Uncertain => "uncertain",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Ended => "ended",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.name() == name)
    }

    /// Started or uncertain: its Agent runs, or may.
    pub(crate) const fn is_running(self) -> bool {
        matches!(self, Self::Started | Self::Uncertain)
    }
}

/// What the CLI can say became of a launch.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Settled {
    Started,
    Failed,
    Uncertain,
}

/// Who asked for a Start.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum Caller {
    Operator,
    /// A host agent crew did not start, with its vendor Session id when its environment gave one,
    /// and whether it sent a token crew could not check.
    HostAgent {
        session: Option<String>,
        unchecked_token: bool,
    },
    /// An Agent crew started: its Principal and its own Start, the Parent.
    Agent {
        parent_principal: String,
        parent_start: String,
    },
}

/// Where a Start's Agent runs, as far as it is known. Filled in as the launch learns it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Place {
    pub(crate) herdr_socket: Option<String>,
    pub(crate) herdr_workspace: Option<String>,
    pub(crate) herdr_tab: Option<String>,
    pub(crate) herdr_pane: Option<String>,
    /// The headless Agent's process group, which its launcher leads.
    pub(crate) process_group: Option<i32>,
    /// When the group's leader started, to tell it from a later process with its number.
    pub(crate) process_started: Option<String>,
    pub(crate) workshop_group: Option<i32>,
    pub(crate) workshop_started: Option<String>,
    pub(crate) workshop_program: Option<String>,
    pub(crate) project_folder: Option<String>,
}

/// One Start, as crew records it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Start {
    /// The Start id, `s<n>`.
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) kind: Kind,
    pub(crate) terminal: Terminal,
    /// The Workshop it runs in, or none for no Isolation.
    pub(crate) workshop: Option<String>,
    pub(crate) principal: String,
    pub(crate) caller: Caller,
    pub(crate) working_folder: String,
    pub(crate) native_flags: Vec<String>,
    /// None for the Kind's default.
    pub(crate) account_folder: Option<String>,
    pub(crate) state: State,
    pub(crate) reason: Option<String>,
    /// Times, in milliseconds since the Unix epoch.
    pub(crate) reserved_at: i64,
    pub(crate) settled_at: Option<i64>,
    pub(crate) ended_at: Option<i64>,
    pub(crate) stopped_at: Option<i64>,
    pub(crate) place: Place,
}

/// Who asks, as the CLI's environment says; the daemon decides what Caller that is.
#[derive(Deserialize, Serialize)]
pub(crate) struct Asking {
    /// The Caller's `FORGE_IDENTITY`, when set.
    pub(crate) token: Option<String>,
    /// Whether `AI_AGENT` is set.
    pub(crate) agent: bool,
    /// The host agent's vendor Session id, when its environment gives one.
    pub(crate) session: Option<String>,
}

/// Never shows the token.
impl std::fmt::Debug for Asking {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Asking")
            .field("token", &self.token.as_ref().map(|_| "…"))
            .field("agent", &self.agent)
            .field("session", &self.session)
            .finish()
    }
}

/// Reserves a Start: makes its Principal, or takes the one given, and signs its token. The same
/// request key returns the same Start, with a freshly signed token.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Reserve {
    /// The CLI's UUID for this request.
    pub(crate) request_key: String,
    pub(crate) kind: Kind,
    pub(crate) label: String,
    pub(crate) terminal: Terminal,
    pub(crate) workshop: Option<String>,
    pub(crate) working_folder: String,
    pub(crate) native_flags: Vec<String>,
    pub(crate) account_folder: Option<String>,
    /// A Principal crew issued before, for `--as`.
    pub(crate) principal: Option<String>,
    pub(crate) caller: Asking,
}

/// A reserved Start and its Agent's token, which crew never stores.
#[derive(Deserialize, Serialize)]
pub(crate) struct Reserved {
    pub(crate) start: Start,
    pub(crate) token: String,
}

impl Operation for Reserve {
    const PATH: &'static str = "/starts/reserve";
    type Answer = Reserved;
    const REPEATABLE: bool = true;
}

/// Records what the launch has learnt of the Place handle; parts it leaves out are kept.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ReportPlace {
    pub(crate) start: String,
    pub(crate) place: Place,
}

impl Operation for ReportPlace {
    const PATH: &'static str = "/starts/report-place";
    type Answer = Start;
    const REPEATABLE: bool = true;
}

/// Records what became of a launch, and answers with the State stored. A Start already settled
/// keeps its State, except that an uncertain one seen running becomes started.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Settle {
    pub(crate) start: String,
    pub(crate) state: Settled,
    pub(crate) reason: Option<String>,
}

impl Operation for Settle {
    const PATH: &'static str = "/starts/settle";
    type Answer = Start;
    const REPEATABLE: bool = true;
}

/// One Start, by its id, or by a Label for its latest Start.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Show {
    pub(crate) selector: String,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Shown {
    pub(crate) start: Start,
}

impl Operation for Show {
    const PATH: &'static str = "/starts/show";
    type Answer = Shown;
}

/// The Running Starts, or with `all` every Start, oldest first.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct List {
    pub(crate) all: bool,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Listed {
    pub(crate) agents: Vec<Start>,
}

impl Operation for List {
    const PATH: &'static str = "/starts/list";
    type Answer = Listed;
}

/// A piece of a headless Start's log, from a byte offset on.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Logs {
    pub(crate) selector: String,
    pub(crate) from: u64,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct LogPiece {
    pub(crate) start: Start,
    /// What the log holds from the offset on, up to a limit; empty at its end.
    pub(crate) text: String,
    /// Where the next piece begins.
    pub(crate) next: u64,
}

impl Operation for Logs {
    const PATH: &'static str = "/starts/logs";
    type Answer = LogPiece;
}

/// A Start to stop, by its id, or by a Label for its Running Start. The answer is the Start with
/// its Place handle: Running, or Ended if it was observed so first.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct StopHandle {
    pub(crate) selector: String,
}

impl Operation for StopHandle {
    const PATH: &'static str = "/starts/stop-handle";
    type Answer = Shown;
}

/// Records that a Start's Agent was stopped, and answers with the State stored. A Start no longer
/// Running keeps its State.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Stopped {
    pub(crate) start: String,
}

impl Operation for Stopped {
    const PATH: &'static str = "/starts/stopped";
    type Answer = Start;
}
