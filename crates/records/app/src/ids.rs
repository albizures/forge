//! The rule for Project Ids: 1 to 64 ASCII letters, digits, `-` and `_`, starting with a letter or
//! digit, so that no id parses as a flag and every id is safe in paths and command lines.
//!
//! A copy of forge-workspaces' rule, not a shared crate: the Tools share conventions, not code.
use crate::RegistrationError;
use std::{fmt, str::FromStr};

/// The longest id, in characters.
const LONGEST: usize = 64;

/// The one immutable identifier of a Project, which follows the rule.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProjectId(String);

impl ProjectId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ProjectId {
    /// `invalid-id`, naming the text and the rule.
    type Err = RegistrationError;

    fn from_str(text: &str) -> Result<Self, RegistrationError> {
        if is_valid_id(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(RegistrationError::new(
                "invalid-id",
                format!(
                    "{text:?} is no Project Id: an id has 1 to {LONGEST} ASCII letters, digits, '-' and '_', and starts with a letter or digit."
                ),
            ))
        }
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<ProjectId> for String {
    fn from(id: ProjectId) -> Self {
        id.0
    }
}

fn is_valid_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=LONGEST).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::ProjectId;

    #[test]
    fn the_rule_allows_letters_digits_dashes_and_underscores_up_to_64() {
        for good in ["a", "9", "factory", "F-1_x", &"a".repeat(64)] {
            assert_eq!(good.parse::<ProjectId>().unwrap().as_str(), good);
        }
        for bad in ["", "-a", "_a", "a.b", "a/b", "a b", "é", &"a".repeat(65)] {
            let refused = bad.parse::<ProjectId>().unwrap_err();
            assert_eq!(refused.code, "invalid-id", "{bad}");
        }
    }
}
