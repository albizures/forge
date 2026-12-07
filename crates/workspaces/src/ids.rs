//! The id rule, shared by Workspace Ids, Slugs and Worktree Ids: 1 to 64 ASCII letters, digits,
//! `-` and `_`, starting with a letter or digit, so that no id parses as a flag and every id is
//! safe in paths, selectors, environment values and command lines.
use crate::failure::{Failure, Word};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The longest id, in characters.
const LONGEST: usize = 64;

/// What an id names, for the refusal of one that breaks the rule.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Workspace,
    Slug,
    Worktree,
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Self::Workspace => "Workspace Id",
            Self::Slug => "Slug",
            Self::Worktree => "Worktree Id",
        }
    }
}

/// An id that follows the rule.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct Id(String);

impl Id {
    pub(crate) fn parse(kind: Kind, text: &str) -> Result<Self, Failure> {
        if follows_the_rule(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(Failure::new(
                Word::InvalidId,
                format!(
                    "{:?} is no {}: an id has 1 to {LONGEST} ASCII letters, digits, '-' and '_', and starts with a letter or digit.",
                    crate::paths::printable(text),
                    kind.noun()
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
impl TryFrom<String> for Id {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if follows_the_rule(&text) {
            Ok(Self(text))
        } else {
            Err(format!("{text:?} breaks the id rule"))
        }
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A Project Reference, `<workspace-id>/<slug>`: a Project named from anywhere. Every
/// Project Reference forge-workspaces shows is made here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProjectReference<'a> {
    workspace: &'a Id,
    slug: &'a Id,
}

impl<'a> ProjectReference<'a> {
    pub(crate) fn new(workspace: &'a Id, slug: &'a Id) -> Self {
        Self { workspace, slug }
    }
}

impl fmt::Display for ProjectReference<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.workspace, self.slug)
    }
}

#[cfg(test)]
mod tests {
    use super::follows_the_rule;

    #[test]
    fn the_rule_allows_letters_digits_dashes_and_underscores_up_to_64() {
        for good in ["a", "9", "factory", "F-1_x", &"a".repeat(64)] {
            assert!(follows_the_rule(good), "{good}");
        }
        for bad in ["", "-a", "_a", "a.b", "a/b", "a b", "é", &"a".repeat(65)] {
            assert!(!follows_the_rule(bad), "{bad}");
        }
    }
}
