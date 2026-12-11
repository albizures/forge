//! How a command fails: a fixed first word, its exit code, and what to do next.
use serde::{Deserialize, Serialize};
use std::fmt;

#[expect(
    clippy::cast_possible_truncation,
    reason = "the contract's exit code is 8"
)]
const NEEDS_OPERATOR: u8 = forge_tool_contract::NEEDS_OPERATOR_EXIT_CODE as u8;

/// The fixed word a failure starts with.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Word {
    Refused,
    RecipientRetired,
    /// It was begun, and something outside the broker did not do its part.
    Failed,
    Usage,
    NoIdentity,
    /// An Identity Token was sent and refused: not well formed, not signed by a trusted Issuer,
    /// expired, or naming a Blocked Principal.
    TokenRefused,
    NotRegistered,
    Displaced,
    AgentRetired,
    BrokerUnavailable,
    VersionMismatch,
    StorageError,
    /// This system cannot do it.
    Unsupported,
    Unknown,
    /// A Spawn may have started an Agent, which was not seen.
    Uncertain,
    /// The daemon's database could not be moved to its schema. Only starting a daemon ends so.
    MigrationFailed,
    /// The daemon's database is not one it may use, and was left untouched. Only starting a
    /// daemon ends so.
    StoreRefused,
}

impl Word {
    /// The exit code that goes with the word.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Refused | Self::RecipientRetired | Self::Failed => 1,
            Self::Usage => 2,
            Self::NoIdentity
            | Self::TokenRefused
            | Self::NotRegistered
            | Self::Displaced
            | Self::AgentRetired => 5,
            Self::BrokerUnavailable
            | Self::VersionMismatch
            | Self::StorageError
            | Self::Unsupported => 6,
            Self::Unknown | Self::Uncertain => 7,
            // The contract's own code, so that a supervisor can tell them from what a restart may
            // cure.
            Self::MigrationFailed | Self::StoreRefused => NEEDS_OPERATOR,
        }
    }

    /// Whether it is only of the attempt that got it, and says nothing of an earlier one whose
    /// answer was lost. A caller's identity is looked at before what an earlier attempt did.
    pub(crate) fn is_of_one_attempt(self) -> bool {
        match self {
            Self::NoIdentity
            | Self::TokenRefused
            | Self::NotRegistered
            | Self::Displaced
            | Self::AgentRetired
            | Self::BrokerUnavailable
            | Self::VersionMismatch
            | Self::StorageError
            | Self::Unsupported => true,
            Self::Refused
            | Self::RecipientRetired
            | Self::Failed
            | Self::Usage
            | Self::Unknown
            | Self::Uncertain
            | Self::MigrationFailed
            | Self::StoreRefused => false,
        }
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::RecipientRetired => "recipient retired",
            Self::Failed => "failed",
            Self::Usage => "usage",
            Self::NoIdentity => "no identity",
            Self::TokenRefused => "token refused",
            Self::NotRegistered => "not registered",
            Self::Displaced => "displaced",
            Self::AgentRetired => "agent retired",
            Self::BrokerUnavailable => "broker unavailable",
            Self::VersionMismatch => "version mismatch",
            Self::StorageError => "storage error",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
            Self::Uncertain => "uncertain",
            Self::MigrationFailed => "migration failed",
            Self::StoreRefused => "store refused",
        }
    }
}

/// A command that did not do what was asked.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Failure {
    /// What kind of failure it is.
    pub word: Word,
    /// Why, in words for the caller.
    pub message: String,
    /// What the caller should do, if anything.
    pub next: Option<String>,
}

impl Failure {
    pub(crate) fn new(word: Word, message: impl Into<String>) -> Self {
        Self {
            word,
            message: message.into(),
            next: None,
        }
    }

    pub(crate) fn refused(message: impl Into<String>) -> Self {
        Self::new(Word::Refused, message)
    }

    pub(crate) fn next(mut self, next: impl Into<String>) -> Self {
        self.next = Some(next.into());
        self
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.word.text(), self.message)?;
        if let Some(next) = &self.next {
            write!(formatter, "\nnext: {next}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}
