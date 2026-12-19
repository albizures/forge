//! Which vendor and Session a caller is.
use crate::{
    failure::{Failure, Word},
    paths::Env,
};
use forge_identity::Principal;
use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, fmt};

/// Whose agent a Session belongs to.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Vendor {
    Claude,
    Pi,
}

impl Vendor {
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

impl From<Vendor> for SessionKind {
    fn from(vendor: Vendor) -> Self {
        match vendor {
            Vendor::Claude => Self::Claude,
            Vendor::Pi => Self::Pi,
        }
    }
}

/// Whose a Session is: a vendor's, or that of an Identity Token's holder, whose one Session has
/// its Principal for an ID.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SessionKind {
    Claude,
    Pi,
    Token,
}

impl SessionKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Pi => "pi",
            Self::Token => "token",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Self::Claude, Self::Pi, Self::Token]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }

    /// What a Name made up for it starts with.
    pub(crate) fn name_prefix(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Pi => "pi",
            // A token holder may be of either vendor, or neither.
            Self::Token => "agent",
        }
    }
}

/// A vendor's own identifier of one of its sessions.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub(crate) struct SessionId(String);

impl SessionId {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::try_from(text.to_owned()).ok()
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

/// The Session a caller says it is, which the daemon accepts without proof; or the one Session of
/// a token holder, which only the daemon makes, from a token it accepted.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub(crate) struct Session {
    /// A request names a vendor's Session only: a token holder's is never taken from a body.
    #[serde(deserialize_with = "vendor_only")]
    pub(crate) vendor: SessionKind,
    pub(crate) id: SessionId,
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
        Ok(Self {
            vendor: vendor.into(),
            id,
        })
    }

    /// The Session a command names, unless its caller holds an Identity Token, which says who it
    /// is instead, whatever Session it runs in.
    pub(crate) fn unless_token(env: &Env) -> Result<Option<Self>, Failure> {
        match token(env) {
            Some(_) => Ok(None),
            None => Self::from_env(env).map(Some),
        }
    }

    /// The vendor's Session that a holder of an Identity Token runs in, if the environment names
    /// one. Only hints depend on it, so anything missing or unfamiliar is no failure.
    pub(crate) fn beside_token(env: &Env) -> Option<Self> {
        token(env).and_then(|_| Self::from_env(env).ok())
    }

    /// Reads a Session as an argument names it: `claude:<id>` or `pi:<id>`.
    pub(crate) fn parse(text: &str) -> Result<Self, &'static str> {
        text.split_once(':')
            .and_then(|(vendor, id)| {
                let vendor = [Vendor::Claude, Vendor::Pi]
                    .into_iter()
                    .map(SessionKind::from)
                    .find(|kind| kind.as_str() == vendor)?;
                let id = SessionId::try_from(id.to_owned()).ok()?;
                Some(Self { vendor, id })
            })
            .ok_or("use claude:<id> or pi:<id>, with the ID that the vendor gave the session")
    }

    /// Of what kind a caller's Session is, if it names none because it holds a token.
    pub(crate) fn kind(session: Option<&Self>) -> SessionKind {
        session.map_or(SessionKind::Token, |session| session.vendor)
    }

    /// The one Session of the holder of a token naming this Principal.
    pub(crate) fn of_token(principal: &Principal) -> Self {
        Self {
            vendor: SessionKind::Token,
            // A Principal is a UUID, which is a session ID.
            id: SessionId(principal.to_string()),
        }
    }
}

fn vendor_only<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<SessionKind, D::Error> {
    Vendor::deserialize(deserializer).map(SessionKind::from)
}

/// The Identity Token a caller holds, from `FORGE_IDENTITY` unless it is empty. The broker sends
/// it as it is; only the daemon reads it.
pub(crate) fn token(env: &Env) -> Option<String> {
    env.get(OsStr::new("FORGE_IDENTITY"))
        .filter(|token| !token.is_empty())
        .map(|token| token.to_string_lossy().into_owned())
}

/// Whether an agent's shell runs this, of whatever vendor. Such a caller is never the Operator.
pub(crate) fn is_agent(env: &Env) -> bool {
    env.contains_key(OsStr::new("AI_AGENT"))
}
