//! Which vendor and Session a caller is. The pane is never identity.
use crate::{
    failure::{Failure, Word},
    paths::Env,
};
use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, fmt, path::Path};

/// Whose agent a Session belongs to.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Vendor {
    Claude,
    Pi,
}

impl Vendor {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Pi => "pi",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Claude, Self::Pi]
            .into_iter()
            .find(|vendor| vendor.as_str() == text)
    }

    /// Reads the vendor from what it puts in `AI_AGENT` for the shells it starts.
    fn from_ai_agent(value: &str) -> Option<Self> {
        let claude_version = value
            .strip_prefix("claude-code_")
            .and_then(|rest| rest.strip_suffix("_agent"));
        match value {
            "pi" => Some(Self::Pi),
            _ => claude_version
                .filter(|version| !version.is_empty())
                .map(|_| Self::Claude),
        }
    }

    /// The only variable this vendor's session ID is taken from.
    fn session_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CODE_SESSION_ID",
            Self::Pi => "PI_SESSION_ID",
        }
    }
}

/// A vendor's own identifier of one of its sessions.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub(crate) struct SessionId(String);

impl SessionId {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SessionId {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
        if (1..=128).contains(&text.len()) && text.bytes().all(plain) {
            Ok(Self(text))
        } else {
            Err("not a session ID")
        }
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The Session a caller says it is. The daemon accepts it without proof.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Session {
    pub(crate) vendor: Vendor,
    pub(crate) id: SessionId,
    /// The socket of the herdr it runs in, as its environment says. The pane that says is never
    /// used, since an agent that another started inherits it.
    pub(crate) herdr: Option<String>,
}

/// Who reads. A caller is the Operator only by saying so.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reader {
    Session(Session),
    Operator,
}

/// Refuses an agent that says it is the Operator.
pub(crate) fn check_operator(env: &Env) -> Result<(), Failure> {
    if is_agent(env) {
        return Err(Failure::refused(
            "--operator is for people, and AI_AGENT is set.",
        ));
    }
    Ok(())
}

impl Session {
    /// Takes the vendor from `AI_AGENT` and the ID from that vendor's variable only, because
    /// either agent may inherit the other's. Anything missing or unfamiliar fails; it is never
    /// guessed, and never the Operator.
    pub(crate) fn from_env(env: &Env) -> Result<Self, Failure> {
        let no_identity = |message: String| {
            Failure::new(Word::NoIdentity, message)
                .next("tell your user. Agents run this from their own shell tool.")
        };
        let Some(agent) = env.get(OsStr::new("AI_AGENT")) else {
            return Err(no_identity(
                "AI_AGENT is not set, so this is no Claude Code or Pi Session.".into(),
            ));
        };
        let vendor = agent
            .to_str()
            .and_then(Vendor::from_ai_agent)
            .ok_or_else(|| {
                no_identity(
                    "AI_AGENT names neither Claude Code nor Pi as this broker knows them.".into(),
                )
            })?;
        let variable = vendor.session_variable();
        let id = env
            .get(OsStr::new(variable))
            .ok_or_else(|| no_identity(format!("{variable} is not set.")))?
            .to_str()
            .and_then(|id| SessionId::try_from(id.to_owned()).ok())
            .ok_or_else(|| no_identity(format!("{variable} does not hold a session ID.")))?;
        let herdr = env
            .get(OsStr::new("HERDR_SOCKET_PATH"))
            .and_then(|socket| socket.to_str())
            .filter(|socket| Path::new(socket).is_absolute())
            .map(str::to_owned);
        Ok(Self { vendor, id, herdr })
    }
}

/// Whether an agent's shell runs this, of whatever vendor. Such a caller is never the Operator.
pub(crate) fn is_agent(env: &Env) -> bool {
    env.contains_key(OsStr::new("AI_AGENT"))
}
