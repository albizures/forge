//! The rule for Project Ids: 1 to 64 ASCII letters, digits, `-` and `_`, starting with a letter or
//! digit, so that no id parses as a flag and every id is safe in paths and command lines.
//!
//! A copy of forge-workspaces' rule, not a shared crate: the Tools share conventions, not code.
use crate::RegistrationError;

/// The longest id, in characters.
const LONGEST: usize = 64;

/// Refuses `text` as a Project Id unless it follows the rule.
/// # Errors
/// Returns `invalid-id`, naming the text and the rule.
pub fn check_project_id(text: &str) -> Result<(), RegistrationError> {
    if is_valid_id(text) {
        Ok(())
    } else {
        Err(RegistrationError::new(
            "invalid-id",
            format!(
                "{text:?} is no Project Id: an id has 1 to {LONGEST} ASCII letters, digits, '-' and '_', and starts with a letter or digit."
            ),
        ))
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
    use super::is_valid_id;

    #[test]
    fn the_rule_allows_letters_digits_dashes_and_underscores_up_to_64() {
        for good in ["a", "9", "factory", "F-1_x", &"a".repeat(64)] {
            assert!(is_valid_id(good), "{good}");
        }
        for bad in ["", "-a", "_a", "a.b", "a/b", "a b", "é", &"a".repeat(65)] {
            assert!(!is_valid_id(bad), "{bad}");
        }
    }
}
