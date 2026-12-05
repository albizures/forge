//! The Profile name rule.

use std::fmt;

/// A valid Profile name: matches `[a-z][a-z0-9-]*` and is at most [`ProfileName::MAX_BYTES`]
/// bytes. Safe in paths and unit names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileName(String);

impl ProfileName {
    /// The longest Profile name, in bytes.
    pub const MAX_BYTES: usize = 32;

    /// The Default Profile's name.
    pub const DEFAULT: &str = "default";

    /// Checks `name` against the Profile name rule.
    ///
    /// # Errors
    ///
    /// Returns a message stating the rule when `name` breaks it.
    pub fn new(name: &str) -> Result<Self, String> {
        let mut chars = name.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && name.len() <= Self::MAX_BYTES;
        if valid {
            Ok(Self(name.to_owned()))
        } else {
            Err(format!(
                "{name:?} is not a Profile name: a Profile name matches [a-z][a-z0-9-]* and is at most {} bytes",
                Self::MAX_BYTES
            ))
        }
    }

    /// The Default Profile.
    #[must_use]
    pub fn default_profile() -> Self {
        Self(Self::DEFAULT.to_owned())
    }

    /// The name itself.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProfileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
