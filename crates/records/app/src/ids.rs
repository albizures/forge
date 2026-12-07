//! The id rule, which Workspace Ids and Slugs follow: 1 to 64 ASCII letters, digits, `-` and `_`, starting with a
//! letter or digit, so that no id parses as a flag and every id is safe in selectors, Project
//! References and command lines.
//!
//! A copy of forge-workspaces' rule, not a shared crate: the Tools share conventions, not code.
use crate::RegistrationError;

/// The longest id, in characters.
const LONGEST: usize = 64;

/// Refuses `text` as a Slug unless it follows the rule.
/// # Errors
/// Returns `invalid-id`, naming the text and the rule.
pub fn check_slug(text: &str) -> Result<(), RegistrationError> {
    check(text, "Slug")
}

/// Refuses `text` as a Workspace Id unless it follows the rule.
/// # Errors
/// Returns `invalid-id`, naming the text and the rule.
pub fn check_workspace_id(text: &str) -> Result<(), RegistrationError> {
    check(text, "Workspace Id")
}

fn check(text: &str, what: &str) -> Result<(), RegistrationError> {
    if follows_the_rule(text) {
        Ok(())
    } else {
        Err(RegistrationError::new(
            "invalid-id",
            format!(
                "{text:?} is no {what}: an id has 1 to {LONGEST} ASCII letters, digits, '-' and '_', and starts with a letter or digit."
            ),
        ))
    }
}

/// Whether `text` follows the id rule.
#[must_use]
pub fn follows_the_rule(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=LONGEST).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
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
