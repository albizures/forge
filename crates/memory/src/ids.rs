//! The Project Id, which a user chooses and every Tool that names Projects shares by convention.
//! The id rule is the family's, in this Tool's own copy.
use crate::{
    failure::{Failure, Word},
    paths::printable,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The longest id, in characters.
const LONGEST: usize = 64;

/// A Project Id that follows the rule: 1 to 64 ASCII letters, digits, `-` and `_`, starting with a
/// letter or digit, so that none parses as a flag.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct ProjectId(String);

impl ProjectId {
    /// Takes an id as a caller gave it.
    pub(crate) fn parse(text: &str) -> Result<Self, Failure> {
        if follows_the_rule(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(Failure::new(
                Word::InvalidId,
                format!(
                    "\"{}\" is no Project Id: an id has 1 to {LONGEST} ASCII letters, digits, '-' and '_', and starts with a letter or digit.",
                    printable(text)
                ),
            ))
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

fn follows_the_rule(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=LONGEST).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Read back from the wire or the store, where only a valid id is ever written.
impl TryFrom<String> for ProjectId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if follows_the_rule(&text) {
            Ok(Self(text))
        } else {
            Err(format!("{text:?} breaks the id rule"))
        }
    }
}

impl From<ProjectId> for String {
    fn from(id: ProjectId) -> Self {
        id.0
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
