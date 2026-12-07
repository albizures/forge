//! How a command fails: a stable failure word, its exit code, why, and what to run next.
//!
//! The daemon's refusals carry their failure word as the JSON-RPC error's data; the CLI adds its
//! own words for what happens before or around a call.
use serde::Serialize;
use std::fmt;

/// A rule refused the command.
pub const REFUSED: u8 = 1;
/// The arguments are not a command.
pub const USAGE: u8 = 2;
/// No daemon of this build's protocol could do it.
pub const UNAVAILABLE: u8 = 6;
/// Something went wrong that is none of the above.
pub const UNKNOWN: u8 = 7;
/// `daemon run` met a store it will never open, or a migration that failed: restarting cannot
/// help, so a supervisor stops. The Tool Contract's exit code 8.
pub const NEEDS_OPERATOR: u8 = 8;

/// A command that did not do what was asked.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Failure {
    /// The stable kebab-case failure word, on standard error and in `--json`.
    pub word: String,
    /// Why, in words for the caller.
    pub message: String,
    /// What the caller could run next, if anything. Human output only.
    #[serde(skip)]
    pub hint: Option<String>,
    /// The exit code that goes with the word.
    #[serde(skip)]
    pub exit_code: u8,
}

impl Failure {
    /// A failure with this word and exit code.
    pub fn new(word: impl Into<String>, exit_code: u8, message: impl Into<String>) -> Self {
        Self {
            word: word.into(),
            message: message.into(),
            hint: None,
            exit_code,
        }
    }

    /// A rule refused it, with this word.
    pub fn refused(word: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(word, REFUSED, message)
    }

    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self::new("usage", USAGE, message)
    }

    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self::new("daemon-unavailable", UNAVAILABLE, message)
    }

    pub(crate) fn unknown(message: impl Into<String>) -> Self {
        Self::new("unknown", UNKNOWN, message)
    }

    /// Adds what the caller could run next.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Adds what the caller could run next, if this failure has the word `word`.
    #[must_use]
    pub(crate) fn hint_on(self, word: &str, hint: impl Into<String>) -> Self {
        if self.word == word {
            self.hint(hint)
        } else {
            self
        }
    }
}

/// Without the program's name, which the CLI puts before it.
impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.word, self.message)?;
        if let Some(hint) = &self.hint {
            write!(formatter, "\nhint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

/// What a typed call's error says, as a failure: the daemon's own word for a refusal, or the
/// client's failure that the transport carried.
pub(crate) fn from_call(error: jsonrpsee::core::client::Error) -> Failure {
    use jsonrpsee::core::client::Error;
    match error {
        Error::Call(refusal) => {
            let word = refusal
                .data()
                .and_then(|data| serde_json::from_str::<String>(data.get()).ok());
            match word {
                Some(word) => Failure::refused(word, refusal.message()),
                None => Failure::unknown(format!(
                    "the daemon could not take the request ({}: {}).",
                    refusal.code(),
                    refusal.message()
                )),
            }
        }
        Error::Transport(error) => match error.downcast::<Failure>() {
            Ok(failure) => *failure,
            Err(error) => Failure::unknown(error.to_string()),
        },
        error => Failure::unknown(format!("the daemon's answer could not be read ({error}).")),
    }
}
