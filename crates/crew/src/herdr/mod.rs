//! crew's own herdr client, pinned to herdr protocol 22. herdr's socket takes one request per
//! connection, each a line of JSON, as is its answer.
mod prompt;
pub(crate) mod tab;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    fmt,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

/// The only herdr protocol crew starts Agents with.
pub(crate) const PROTOCOL: u64 = 22;

/// How much of an answer is read, in bytes.
const LONGEST: u64 = 16 * 1024 * 1024;

/// What herdr says of a tab only if it opened none.
const TAB_REFUSED: [&str; 1] = ["workspace_not_found"];

/// What herdr says of input only if it typed none.
const INPUT_REFUSED: [&str; 1] = ["pane_not_found"];

/// Why a request has no answer to use.
#[derive(Debug)]
pub(crate) enum Unanswered {
    /// Nothing accepted the request.
    NotSent(io::Error),
    /// herdr may have acted on the request, but its answer did not arrive in time.
    Lost(io::Error),
    /// herdr refused, with this code.
    Refused(String),
    /// It is not an answer that crew knows.
    Unreadable,
}

impl Unanswered {
    /// Whether herdr said it did nothing, as it does only for a refusal among these codes.
    fn refused_among(&self, codes: &[&str]) -> bool {
        matches!(self, Self::Refused(code) if codes.contains(&code.as_str()))
    }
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

/// The herdr with this socket, asked with a time limit for each request.
pub(crate) struct Herdr<'a> {
    pub(crate) socket: &'a Path,
}

impl Herdr<'_> {
    /// Asks for something, giving up on its answer at the deadline.
    fn request(
        &self,
        method: &str,
        params: &Value,
        deadline: Instant,
    ) -> Result<Value, Unanswered> {
        let left = || {
            deadline
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
                .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
        };
        let mut stream = UnixStream::connect(self.socket).map_err(Unanswered::NotSent)?;
        let mut line = json!({"id": "crew", "method": method, "params": params}).to_string();
        line.push('\n');
        stream
            .set_write_timeout(Some(left().map_err(Unanswered::NotSent)?))
            .and_then(|()| stream.write_all(line.as_bytes()))
            .map_err(Unanswered::Lost)?;
        line.clear();
        let mut reader = BufReader::new(stream.take(LONGEST));
        loop {
            // A read that times out may have read part of the line, which is kept.
            let timeout = left().map_err(Unanswered::Lost)?;
            reader
                .get_ref()
                .get_ref()
                .set_read_timeout(Some(timeout))
                .map_err(Unanswered::Lost)?;
            match reader.read_line(&mut line) {
                Ok(_) => break,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) && left().is_ok() => {}
                Err(error) => return Err(Unanswered::Lost(error)),
            }
        }
        if !line.ends_with('\n') {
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

    /// Which protocol it speaks.
    pub(crate) fn protocol(&self, limit: Duration) -> Result<u64, Unanswered> {
        let answer = self.request("ping", &json!({}), Instant::now() + limit)?;
        let Pong::Pong { protocol } = read(answer)?;
        Ok(protocol)
    }

    /// Opens a tab that takes no focus, and returns it and its pane.
    pub(crate) fn open_tab(
        &self,
        tab: &NewTab<'_>,
        deadline: Instant,
    ) -> Result<Opened, Unanswered> {
        let params = json!({
            "workspace_id": tab.workspace,
            "cwd": tab.folder,
            "label": tab.label,
            "focus": false,
            "env": tab.env,
        });
        let Created::TabCreated { tab, root_pane } =
            read(self.request("tab.create", &params, deadline)?)?;
        Ok(Opened {
            tab: tab.id,
            pane: root_pane.id,
        })
    }

    /// Whether a tab has this pane and no other.
    pub(crate) fn is_alone(&self, opened: &Opened, deadline: Instant) -> Result<bool, Unanswered> {
        let answer = self.request("pane.get", &json!({"pane_id": opened.pane}), deadline)?;
        let OnePane::PaneInfo { pane } = read(answer)?;
        let answer = self.request("tab.get", &json!({"tab_id": opened.tab}), deadline)?;
        let OneTab::TabInfo { tab } = read(answer)?;
        Ok(pane.tab == opened.tab && tab.panes == 1)
    }

    /// Closes a tab with everything that runs in it.
    pub(crate) fn close_tab(&self, tab: &str, deadline: Instant) -> Result<(), Unanswered> {
        let answer = self.request("tab.close", &json!({"tab_id": tab}), deadline)?;
        let Done::Ok {} = read(answer)?;
        Ok(())
    }

    /// The shell of a pane, if nothing else is in the foreground there. It need not be at its
    /// prompt.
    pub(crate) fn bare_shell(
        &self,
        pane: &str,
        deadline: Instant,
    ) -> Result<Option<u32>, Unanswered> {
        let params = json!({"pane_id": pane});
        let Processes::PaneProcessInfo { process_info } =
            read(self.request("pane.process_info", &params, deadline)?)?;
        let Ok([only]) = <[Process; 1]>::try_from(process_info.foreground) else {
            return Ok(None);
        };
        let alone =
            process_info.shell == Some(only.pid) && process_info.foreground_group == Some(only.pid);
        Ok(alone.then_some(only.pid))
    }

    /// Has herdr type this line into a pane and press Enter. That it accepts says only that it
    /// will type it.
    pub(crate) fn run(&self, pane: &str, line: &str, deadline: Instant) -> Result<(), Unanswered> {
        let params = json!({"pane_id": pane, "text": line, "keys": ["Enter"]});
        let Done::Ok {} = read(self.request("pane.send_input", &params, deadline)?)?;
        Ok(())
    }

    /// Whether herdr shows an agent of this name in this pane.
    pub(crate) fn shows(
        &self,
        kind: &str,
        pane: &str,
        deadline: Instant,
    ) -> Result<bool, Unanswered> {
        let List::AgentList { agents } = read(self.request("agent.list", &json!({}), deadline)?)?;
        Ok(agents
            .iter()
            .any(|agent| agent.pane == pane && agent.agent.as_deref() == Some(kind)))
    }
}

/// A tab to open.
pub(crate) struct NewTab<'a> {
    pub(crate) workspace: &'a str,
    pub(crate) folder: &'a str,
    pub(crate) label: &'a str,
    /// What its shell's environment gets besides herdr's own.
    pub(crate) env: Value,
}

/// A tab herdr opened, and its pane.
pub(crate) struct Opened {
    pub(crate) tab: String,
    pub(crate) pane: String,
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

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Pong {
    Pong { protocol: u64 },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Created {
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

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Done {
    Ok {},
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
    /// The program herdr detected, which for a crew Start is its launcher's name, the Kind.
    agent: Option<String>,
}

fn read<T: DeserializeOwned>(answer: Value) -> Result<T, Unanswered> {
    serde_json::from_value(answer).map_err(|_| Unanswered::Unreadable)
}
