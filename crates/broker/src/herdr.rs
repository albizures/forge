//! herdr's socket: one request per connection, each a line of JSON, as is its answer.
use crate::{identity::Vendor, wire::sighting::State};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{fmt, io, path::Path};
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

fn read<T: DeserializeOwned>(answer: Value) -> Result<T, Unanswered> {
    serde_json::from_value(answer).map_err(|_| Unanswered::Unreadable)
}
