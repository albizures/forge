//! The Profile name rule.

use std::{ffi::OsStr, fmt};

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

    /// The Profile selection rule: `flag` (`--profile`), else `forge_profile`
    /// (`FORGE_PROFILE`) if it is set and nonempty, else the Default Profile.
    ///
    /// # Errors
    ///
    /// The selected name breaks the Profile name rule.
    pub fn select(flag: Option<&str>, forge_profile: Option<&OsStr>) -> Result<Self, String> {
        if let Some(name) = flag {
            return Self::new(name);
        }
        match forge_profile.filter(|value| !value.is_empty()) {
            None => Ok(Self::default_profile()),
            Some(value) => value.to_str().map_or_else(
                || Err("FORGE_PROFILE is not UTF-8, so it is not a Profile name".to_owned()),
                |name| Self::new(name).map_err(|error| format!("FORGE_PROFILE: {error}")),
            ),
        }
    }

    /// The Default Profile.
    #[must_use]
    pub fn default_profile() -> Self {
        Self(Self::DEFAULT.to_owned())
    }

    /// ` --profile <name>`, or nothing for the Default Profile. Appended to a command forgeup
    /// suggests, it makes the command right whatever `FORGE_PROFILE` is.
    #[must_use]
    pub fn flag(&self) -> String {
        if *self == Self::default_profile() {
            String::new()
        } else {
            format!(" --profile {self}")
        }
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
