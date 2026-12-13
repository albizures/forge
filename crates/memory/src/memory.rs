//! What a Memory is: the rules of its text, and the state that follows from its use and age.
use crate::{
    failure::{Failure, Word},
    ids::ProjectId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The longest Summary, in characters.
const LONGEST_SUMMARY: usize = 200;

/// The longest Body, in bytes.
const LONGEST_BODY: usize = 4096;

/// The longest author, in characters.
const LONGEST_AUTHOR: usize = 100;

/// How long a Memory stays current after it was written or last confirmed, in milliseconds.
const STALE_AFTER: i64 = 30 * 24 * 60 * 60 * 1000;

/// A Summary that follows the rules. Like the other text here it is not `Debug`, so that it stays
/// out of logs.
pub(crate) struct Summary(String);

impl Summary {
    /// Takes a Summary as a caller gave it.
    pub(crate) fn parse(text: &str) -> Result<Self, Failure> {
        line(text, LONGEST_SUMMARY)
            .map(Self)
            .map_err(|broken| Failure::new(Word::InvalidSummary, format!("the Summary {broken}")))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// A Body that follows the rules, exactly as it was given.
pub(crate) struct Body(String);

impl Body {
    /// Takes a Body as a caller gave it. A blank one is none.
    pub(crate) fn parse(bytes: Vec<u8>) -> Result<Option<Self>, Failure> {
        let invalid = |broken: &str| Failure::new(Word::InvalidBody, format!("the Body {broken}"));
        let text = String::from_utf8(bytes).map_err(|_| invalid("is not UTF-8."))?;
        if text.trim().is_empty() {
            return Ok(None);
        }
        if text.len() > LONGEST_BODY {
            return Err(invalid(&format!(
                "is {} bytes long; the limit is {LONGEST_BODY}.",
                text.len()
            )));
        }
        Ok(Some(Self(text)))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_string(self) -> String {
        self.0
    }
}

/// An author that follows the rules.
pub(crate) struct Author(String);

impl Author {
    /// Takes an author as a caller gave it.
    pub(crate) fn parse(text: &str) -> Result<Self, Failure> {
        line(text, LONGEST_AUTHOR)
            .map(Self)
            .map_err(|broken| Failure::new(Word::InvalidAuthor, format!("the author {broken}")))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Takes one line of text without the spaces around it, or says which rule it breaks.
fn line(text: &str, longest: usize) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("is blank.".to_owned());
    }
    // A line break at either end is refused like any other, not trimmed.
    let line = text
        .trim_matches(|end: char| end.is_whitespace() && !breaks_line(end) && !end.is_control());
    if line.contains(breaks_line) {
        return Err("is not on one line.".to_owned());
    }
    if let Some(control) = line.chars().find(|character| character.is_control()) {
        return Err(format!(
            "holds a control character ({}).",
            control.escape_default()
        ));
    }
    let length = line.chars().count();
    if length > longest {
        return Err(format!(
            "is {length} characters long; the limit is {longest}."
        ));
    }
    Ok(line.to_owned())
}

fn breaks_line(character: char) -> bool {
    matches!(
        character,
        '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// What a caller says of a Memory, checked.
pub(crate) struct NewMemory {
    pub(crate) summary: Summary,
    pub(crate) body: Option<Body>,
    pub(crate) project_scope: BTreeSet<ProjectId>,
    pub(crate) author: Option<Author>,
}

/// What a caller changes of a Memory, checked. What is not given stays.
pub(crate) struct Edit {
    pub(crate) summary: Option<Summary>,
    pub(crate) body: BodyEdit,
    /// Replaces the whole Project Scope.
    pub(crate) project_scope: Option<BTreeSet<ProjectId>>,
    /// Who writes the new text, if any is given.
    pub(crate) author: Option<Author>,
}

pub(crate) enum BodyEdit {
    Keep,
    Remove,
    Replace(Body),
}

/// A Memory as it is kept. Times are milliseconds since the Unix epoch.
pub(crate) struct Memory {
    /// The Memory Identifier.
    pub(crate) id: i64,
    pub(crate) summary: String,
    pub(crate) body: Option<String>,
    /// By Project Id. Empty means everywhere.
    pub(crate) project_scope: Vec<ProjectId>,
    /// Whoever wrote the current text.
    pub(crate) author: Option<String>,
    pub(crate) created: i64,
    /// When the Summary or Body last changed.
    pub(crate) written: i64,
    /// In the order they were made.
    pub(crate) confirmations: Vec<Confirmation>,
}

/// A statement that a later session relied on a Memory and it held.
#[derive(Deserialize, Serialize)]
pub(crate) struct Confirmation {
    pub(crate) at: i64,
    pub(crate) author: Option<String>,
}

/// What a Memory's use and age make of it: exactly one of these.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    /// Nobody wrote or confirmed it for 30 days
    Stale,
    /// A Promotion Candidate: not Stale, and confirmed
    Candidate,
    /// Neither
    Unconfirmed,
}

impl State {
    /// The state as it is printed.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Stale => "stale",
            Self::Candidate => "candidate",
            Self::Unconfirmed => "unconfirmed",
        }
    }
}

impl Memory {
    /// When it was written or last confirmed, whichever is later. Its age counts from here.
    pub(crate) fn touched(&self) -> i64 {
        let confirmed = self
            .confirmations
            .iter()
            .map(|confirmation| confirmation.at);
        confirmed.fold(self.written, i64::max)
    }

    pub(crate) fn state(&self, now: i64) -> State {
        if now.saturating_sub(self.touched()) >= STALE_AFTER {
            State::Stale
        } else if self.confirmations.is_empty() {
            State::Unconfirmed
        } else {
            State::Candidate
        }
    }

    /// Whether the Summary or the Body holds this text, in any case.
    pub(crate) fn mentions(&self, text: &str) -> bool {
        let text = without_case(text);
        [Some(&self.summary), self.body.as_ref()]
            .into_iter()
            .flatten()
            .any(|own| without_case(own).contains(&text))
    }
}

/// Text in a form that two texts differing only in case share. By way of upper case, so that
/// letters with several lower-case forms, such as the Greek sigma, become one.
fn without_case(text: &str) -> String {
    text.chars()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::State;
    use clap::ValueEnum as _;

    /// The printed state, the one in JSON and the one `list --state` takes are one word.
    #[test]
    fn every_state_is_printed_as_it_is_serialised_and_given() {
        for state in State::value_variants() {
            let text = state.text();
            assert_eq!(serde_json::to_value(state).unwrap(), text);
            assert_eq!(state.to_possible_value().unwrap().get_name(), text);
        }
    }
}
