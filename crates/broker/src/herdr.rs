//! herdr's socket: one request per connection, each a line of JSON, as is its answer.
use crate::{
    identity::Vendor,
    wire::{sighting::State, spawn::Place},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{fmt, io, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

/// How much of an answer is read, in bytes.
const LONGEST: u64 = 16 * 1024 * 1024;

/// Why a request has no answer to use.
#[derive(Debug)]
pub(crate) enum Unanswered {
    /// Nothing accepted the request.
    NotSent(io::Error),
    /// herdr may have acted on the request, but its answer did not arrive.
    Lost(io::Error),
    /// herdr refused, with this code.
    Refused(String),
    /// It is not an answer that this broker knows.
    Unreadable,
}

impl fmt::Display for Unanswered {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSent(error) => write!(formatter, "not reachable ({error})"),
            Self::Lost(error) => write!(formatter, "no answer ({error})"),
            Self::Refused(code) => write!(formatter, "refused ({code:?})"),
            Self::Unreadable => formatter.write_str("its answer cannot be read"),
        }
    }
}

/// An agent that herdr shows in a pane.
pub(crate) struct Shown {
    /// Its session, if herdr knows it and its vendor is one that broker does.
    session: Option<(Vendor, String)>,
    pub(crate) pane: String,
    pub(crate) state: State,
}

impl Shown {
    pub(crate) fn is(&self, vendor: Vendor, session: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|(its_vendor, its_id)| *its_vendor == vendor && its_id == session)
    }
}

/// Asks the herdr with this socket for something. Sets no time limit.
pub(crate) async fn request(
    socket: &Path,
    method: &str,
    params: &Value,
) -> Result<Value, Unanswered> {
    let mut stream = UnixStream::connect(socket)
        .await
        .map_err(Unanswered::NotSent)?;
    let mut line = json!({"id": "broker", "method": method, "params": params}).to_string();
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .await
        .map_err(Unanswered::Lost)?;
    line.clear();
    BufReader::new(stream)
        .take(LONGEST)
        .read_line(&mut line)
        .await
        .map_err(Unanswered::Lost)?;
    if line.is_empty() {
        return Err(Unanswered::Lost(io::ErrorKind::UnexpectedEof.into()));
    }
    match serde_json::from_str(&line) {
        Ok(Answer {
            error: Some(error), ..
        }) => Err(Unanswered::Refused(error.code)),
        Ok(Answer {
            result: Some(result),
            error: None,
        }) => Ok(result),
        _ => Err(Unanswered::Unreadable),
    }
}

#[derive(Deserialize)]
struct Answer {
    result: Option<Value>,
    error: Option<Refusal>,
}

#[derive(Deserialize)]
struct Refusal {
    code: String,
}

/// Lists every agent in the herdr with this socket.
pub(crate) async fn agents(socket: &Path) -> Result<Vec<Shown>, Unanswered> {
    let answer = request(socket, "agent.list", &json!({})).await?;
    let List::AgentList { agents } = read(answer)?;
    agents.into_iter().map(Agent::shown).collect()
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum List {
    AgentList { agents: Vec<Agent> },
}

#[derive(Deserialize)]
struct Agent {
    #[serde(rename = "pane_id")]
    pane: String,
    #[serde(rename = "agent_status")]
    state: String,
    #[serde(rename = "agent_session")]
    session: Option<AgentSession>,
}

impl Agent {
    fn shown(self) -> Result<Shown, Unanswered> {
        Ok(Shown {
            session: match self.session {
                Some(session) => session.read()?,
                None => None,
            },
            pane: self.pane,
            state: State::said(&self.state),
        })
    }
}

#[derive(Deserialize)]
struct AgentSession {
    agent: String,
    kind: String,
    value: String,
}

impl AgentSession {
    /// Reads the session's ID. Another vendor's may have any form; one in an unfamiliar form that
    /// may be a Session of ours makes the whole answer unreadable, as it may be the one sought.
    fn read(self) -> Result<Option<(Vendor, String)>, Unanswered> {
        let Some(vendor) = Vendor::parse(&self.agent) else {
            return Ok(None);
        };
        let id = match (vendor, self.kind.as_str()) {
            (Vendor::Claude, "id") => self.value,
            (Vendor::Pi, "path") => {
                let file = Path::new(&self.value)
                    .file_stem()
                    .and_then(|stem| stem.to_str());
                let file = file.ok_or(Unanswered::Unreadable)?;
                // The time it began comes first.
                file.split_once('_').map_or(file, |(_, id)| id).to_owned()
            }
            _ => return Err(Unanswered::Unreadable),
        };
        Ok(Some((vendor, id)))
    }
}

/// What herdr says if it has no agent with the name it was asked for.
pub(crate) const NO_AGENT: &str = "agent_not_found";

/// Looks up the agent with this name in herdr.
pub(crate) async fn agent(socket: &Path, name: &str) -> Result<Shown, Unanswered> {
    let answer = request(socket, "agent.get", &json!({"target": name})).await?;
    let OneAgent::AgentInfo { agent } = read(answer)?;
    agent.shown()
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OneAgent {
    AgentInfo { agent: Agent },
}

/// Asks which protocol the herdr with this socket speaks.
pub(crate) async fn protocol(socket: &Path) -> Result<u64, Unanswered> {
    let Pong::Pong { protocol } = read(request(socket, "ping", &json!({})).await?)?;
    Ok(protocol)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Pong {
    Pong { protocol: u64 },
}

/// A tab to open, which takes no focus.
pub(crate) struct NewTab<'a> {
    pub(crate) workspace: &'a str,
    pub(crate) directory: &'a str,
    pub(crate) label: &'a str,
    pub(crate) environment: Value,
}

pub(crate) async fn open_tab(socket: &Path, tab: NewTab<'_>) -> Result<Place, Unanswered> {
    let params = json!({
        "workspace_id": tab.workspace,
        "cwd": tab.directory,
        "label": tab.label,
        "focus": false,
        "env": tab.environment,
    });
    let Opened::TabCreated { tab, root_pane } =
        read(request(socket, "tab.create", &params).await?)?;
    Ok(Place {
        tab: tab.id,
        pane: root_pane.id,
    })
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Opened {
    TabCreated { tab: Tab, root_pane: Pane },
}

#[derive(Deserialize)]
struct Tab {
    #[serde(rename = "tab_id")]
    id: String,
}

#[derive(Deserialize)]
struct Pane {
    #[serde(rename = "pane_id")]
    id: String,
}

/// Whether a tab has this pane and no other.
pub(crate) async fn is_alone(socket: &Path, place: &Place) -> Result<bool, Unanswered> {
    let answer = request(socket, "pane.get", &json!({"pane_id": place.pane})).await?;
    let OnePane::PaneInfo { pane } = read(answer)?;
    let answer = request(socket, "tab.get", &json!({"tab_id": place.tab})).await?;
    let OneTab::TabInfo { tab } = read(answer)?;
    Ok(pane.tab == place.tab && tab.panes == 1)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OnePane {
    PaneInfo { pane: InTab },
}

#[derive(Deserialize)]
struct InTab {
    #[serde(rename = "tab_id")]
    tab: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OneTab {
    TabInfo { tab: Panes },
}

#[derive(Deserialize)]
struct Panes {
    #[serde(rename = "pane_count")]
    panes: usize,
}

/// Closes a tab with everything that runs in it.
pub(crate) async fn close_tab(socket: &Path, tab: &str) -> Result<(), Unanswered> {
    let answer = request(socket, "tab.close", &json!({"tab_id": tab})).await?;
    let Closed::Ok {} = read(answer)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Closed {
    Ok {},
}

/// The shell of a pane.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Shell {
    pub(crate) process: u32,
    /// The program it is, as herdr names it.
    pub(crate) name: Option<String>,
}

impl Shell {
    /// Whether it is one that is known to look as it does at its prompt. Any other program may
    /// look the same.
    pub(crate) fn is_known(&self) -> bool {
        matches!(self.name.as_deref(), Some("bash" | "zsh"))
    }
}

/// Finds the shell of a pane, if nothing else is in the foreground there. It need not be at its
/// prompt.
pub(crate) async fn bare_shell(socket: &Path, pane: &str) -> Result<Option<Shell>, Unanswered> {
    let params = json!({"pane_id": pane});
    let Processes::PaneProcessInfo { process_info } =
        read(request(socket, "pane.process_info", &params).await?)?;
    let Ok([only]) = <[Process; 1]>::try_from(process_info.foreground) else {
        return Ok(None);
    };
    let alone =
        process_info.shell == Some(only.pid) && process_info.foreground_group == Some(only.pid);
    Ok(alone.then_some(Shell {
        process: only.pid,
        name: only.name,
    }))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Processes {
    PaneProcessInfo { process_info: ProcessInfo },
}

#[derive(Deserialize)]
struct ProcessInfo {
    #[serde(rename = "shell_pid")]
    shell: Option<u32>,
    #[serde(rename = "foreground_process_group_id")]
    foreground_group: Option<u32>,
    #[serde(rename = "foreground_processes")]
    foreground: Vec<Process>,
}

#[derive(Deserialize)]
struct Process {
    pid: u32,
    name: Option<String>,
}

/// An agent to start in a pane.
pub(crate) struct NewAgent<'a> {
    pub(crate) name: &'a str,
    pub(crate) vendor: Vendor,
    pub(crate) pane: &'a str,
    pub(crate) arguments: &'a [String],
    pub(crate) limit: Duration,
}

/// What herdr says if the pane's shell is not free. Nothing was started then.
pub(crate) const PANE_BUSY: &str = "agent_pane_busy";

/// What else herdr 0.9.5 says only before it types anything, so that nothing was started.
pub(crate) const START_REFUSED: [&str; 6] = [
    "agent_pane_not_found",
    "agent_name_taken",
    "invalid_agent_name",
    "unsupported_agent_kind",
    "invalid_agent_argument",
    "invalid_agent_timeout",
];

/// What herdr 0.9.5 says of a tab only if it opened none.
pub(crate) const TAB_REFUSED: [&str; 1] = ["workspace_not_found"];

/// What herdr 0.9.5 says only of a tab that stays.
pub(crate) const CLOSE_REFUSED: [&str; 1] = ["tab_close_failed"];

/// Has herdr type the command that starts an agent. That it accepts does not say that the agent
/// runs.
pub(crate) async fn start_agent(socket: &Path, agent: &NewAgent<'_>) -> Result<(), Unanswered> {
    let params = json!({
        "name": agent.name,
        "kind": agent.vendor.as_str(),
        "pane_id": agent.pane,
        "args": agent.arguments,
        "timeout_ms": u64::try_from(agent.limit.as_millis()).unwrap_or(u64::MAX),
    });
    let StartedAgent::AgentStarted {} = read(request(socket, "agent.start", &params).await?)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum StartedAgent {
    AgentStarted {},
}

fn read<T: DeserializeOwned>(answer: Value) -> Result<T, Unanswered> {
    serde_json::from_value(answer).map_err(|_| Unanswered::Unreadable)
}
