//! How a command fails: a stable failure word, its exit code, why, and what to run next.
use serde::{Deserialize, Serialize};
use std::fmt;

#[expect(
    clippy::cast_possible_truncation,
    reason = "the contract's exit code is 8"
)]
const NEEDS_OPERATOR: u8 = forge_tool_contract::NEEDS_OPERATOR_EXIT_CODE as u8;

/// The stable failure word a failure is known by, on standard error and in `--json`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Word {
    /// A rule other than the named ones below refused it, such as a held lock.
    Refused,
    /// The arguments are not a command.
    Usage,
    /// Only the Operator may do it, and the caller did not say it is the Operator, or is an agent.
    OperatorOnly,
    /// The signing key in the daemon's directory cannot be read, or is no PASERK `k4.secret`.
    KeyUnusable,
    /// No Start has the id, or the Label, that was given.
    UnknownStart,
    /// The Agent Kind's program is not on the Caller's `PATH`.
    KindMissing,
    /// The working folder does not exist, or is no folder.
    FolderMissing,
    /// A native flag clashes with what crew does: a prompt, a print or non-interactive flag, or a
    /// key.
    FlagRefused,
    /// The account has not trusted the working folder, so the Agent would stop at a trust prompt.
    FolderUntrusted,
    /// The Label is not of a Label's form.
    LabelInvalid,
    /// Another Start that is reserved or Running has the Label.
    LabelTaken,
    /// `--as` names a Principal crew never issued, or one a Running Start acts as.
    PrincipalRefused,
    /// The Roster cannot be read, or says something `up` does not take; nothing was started.
    RosterInvalid,
    /// The Start failed: nothing of it runs.
    Failed,
    /// The Start's Agent may be running, but crew cannot tell.
    Uncertain,
    /// `stop` could not end the Agent's process; the Start's State is unchanged.
    StopFailed,
    /// No daemon can be reached, or it closed the connection before answering.
    DaemonUnavailable,
    /// A check before a Workshop Start failed: the workshop, a tunnel it requires, a folder or the
    /// Kind inside is not as a Start needs. The message says what to fix.
    WorkshopRefused,
    /// The `workshop` program is not on `PATH`, or did not answer.
    WorkshopUnavailable,
    /// The herdr chosen for a tab does not answer, or does not say which protocol it speaks.
    HerdrUnavailable,
    VersionMismatch,
    StorageError,
    /// This system cannot do it.
    Unsupported,
    /// Something went wrong that is none of the above.
    Unknown,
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
            Self::Refused
            | Self::OperatorOnly
            | Self::KeyUnusable
            | Self::UnknownStart
            | Self::KindMissing
            | Self::FolderMissing
            | Self::FlagRefused
            | Self::FolderUntrusted
            | Self::LabelInvalid
            | Self::LabelTaken
            | Self::PrincipalRefused
            | Self::RosterInvalid
            | Self::Failed
            | Self::StopFailed
            | Self::WorkshopRefused => 1,
            Self::Usage => 2,
            Self::DaemonUnavailable
            | Self::HerdrUnavailable
            | Self::WorkshopUnavailable
            | Self::VersionMismatch
            | Self::StorageError
            | Self::Unsupported => 6,
            Self::Unknown | Self::Uncertain => 7,
            // The contract's own code, so that a supervisor can tell them from what a restart may
            // cure.
            Self::MigrationFailed | Self::StoreRefused => NEEDS_OPERATOR,
        }
    }

    /// The word as it is printed.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Usage => "usage",
            Self::OperatorOnly => "operator-only",
            Self::KeyUnusable => "key-unusable",
            Self::UnknownStart => "unknown-start",
            Self::KindMissing => "kind-missing",
            Self::FolderMissing => "folder-missing",
            Self::FlagRefused => "flag-refused",
            Self::FolderUntrusted => "folder-untrusted",
            Self::LabelInvalid => "label-invalid",
            Self::LabelTaken => "label-taken",
            Self::PrincipalRefused => "principal-refused",
            Self::RosterInvalid => "roster-invalid",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
            Self::StopFailed => "stop-failed",
            Self::DaemonUnavailable => "daemon-unavailable",
            Self::HerdrUnavailable => "herdr-unavailable",
            Self::WorkshopRefused => "workshop-refused",
            Self::WorkshopUnavailable => "workshop-unavailable",
            Self::VersionMismatch => "version-mismatch",
            Self::StorageError => "storage-error",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
            Self::MigrationFailed => "migration-failed",
            Self::StoreRefused => "store-refused",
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
    /// What the caller could run next, if anything. Human output only.
    pub hint: Option<String>,
}

impl Failure {
    pub(crate) fn new(word: Word, message: impl Into<String>) -> Self {
        Self {
            word,
            message: message.into(),
            hint: None,
        }
    }

    pub(crate) fn refused(message: impl Into<String>) -> Self {
        Self::new(Word::Refused, message)
    }

    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// Without the program's name, which the CLI puts before it.
impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.word.text(), self.message)?;
        if let Some(hint) = &self.hint {
            write!(formatter, "\nhint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

#[cfg(test)]
mod tests {
    use super::Word;

    const EVERY_WORD: [Word; 26] = [
        Word::Refused,
        Word::Usage,
        Word::OperatorOnly,
        Word::KeyUnusable,
        Word::UnknownStart,
        Word::KindMissing,
        Word::FolderMissing,
        Word::FlagRefused,
        Word::FolderUntrusted,
        Word::LabelInvalid,
        Word::LabelTaken,
        Word::PrincipalRefused,
        Word::RosterInvalid,
        Word::Failed,
        Word::Uncertain,
        Word::StopFailed,
        Word::DaemonUnavailable,
        Word::HerdrUnavailable,
        Word::WorkshopRefused,
        Word::WorkshopUnavailable,
        Word::VersionMismatch,
        Word::StorageError,
        Word::Unsupported,
        Word::Unknown,
        Word::MigrationFailed,
        Word::StoreRefused,
    ];

    /// The printed word and the JSON word are one word.
    #[test]
    fn every_word_is_printed_as_it_is_serialised() {
        for word in EVERY_WORD {
            assert_eq!(
                serde_json::to_value(word).unwrap(),
                serde_json::Value::from(word.text())
            );
        }
    }

    /// Skills test for the words, so the user guide lists every one with its exit code.
    #[test]
    fn the_readme_lists_every_word_with_its_exit_code() {
        let readme = include_str!("../README.md");
        for word in EVERY_WORD {
            let row = format!("| `{}` | {} |", word.text(), word.exit_code());
            assert!(readme.contains(&row), "{row}");
        }
    }
}
