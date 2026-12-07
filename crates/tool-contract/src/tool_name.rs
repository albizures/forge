//! The Tool Name rule and the names derived from a valid Tool Name.

use std::ffi::OsString;
use std::path::PathBuf;
use std::str::FromStr;
use std::{env, fmt};

/// A valid Tool Name: matches `[a-z][a-z0-9]*` and is at most [`ToolName::MAX_BYTES`] bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ToolName(String);

/// Why a string is not a valid Tool Name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolNameError {
    /// The name is empty.
    Empty,
    /// The name is longer than [`ToolName::MAX_BYTES`].
    TooLong {
        /// The name's length in bytes.
        bytes: usize,
    },
    /// The first character is not a lowercase ASCII letter.
    InvalidStart(char),
    /// A later character is not a lowercase ASCII letter or an ASCII digit.
    InvalidCharacter(char),
}

impl ToolName {
    /// The longest Tool Name, in bytes.
    pub const MAX_BYTES: usize = 16;

    /// Checks `name` against the Tool Name rule.
    ///
    /// # Errors
    ///
    /// Returns the first way in which `name` breaks the rule.
    pub fn new(name: &str) -> Result<Self, ToolNameError> {
        let mut chars = name.chars();
        let first = chars.next().ok_or(ToolNameError::Empty)?;
        if !first.is_ascii_lowercase() {
            return Err(ToolNameError::InvalidStart(first));
        }
        if let Some(bad) = chars.find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit())) {
            return Err(ToolNameError::InvalidCharacter(bad));
        }
        if name.len() > Self::MAX_BYTES {
            return Err(ToolNameError::TooLong { bytes: name.len() });
        }
        Ok(Self(name.to_owned()))
    }

    /// The Tool Name itself.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The Tool's program name, `forge-<name>`.
    #[must_use]
    pub fn program_name(&self) -> String {
        format!("forge-{}", self.0)
    }

    /// The file name of the Tool's socket inside its directory, `<name>.sock`.
    #[must_use]
    pub fn socket_file_name(&self) -> String {
        format!("{}.sock", self.0)
    }

    /// The environment variable the Tool uses to find its directory, `FORGE_<NAME>_DIR`. The Tool also
    /// reads `FORGE_<NAME>_LOG`, which only sets its daemon's log level.
    #[must_use]
    pub fn dir_variable(&self) -> String {
        format!("FORGE_{}_DIR", self.0.to_ascii_uppercase())
    }

    /// The standalone default directory, read from this process's environment.
    ///
    /// See [`ToolName::standalone_dir_from`].
    #[must_use]
    pub fn standalone_dir(&self) -> Option<PathBuf> {
        self.standalone_dir_from(|key| env::var_os(key))
    }

    /// The directory a Tool run by hand without `--dir` may default to: `FORGE_<NAME>_DIR` if
    /// set, else `$HOME/.local/share/forge-<name>`. `XDG_DATA_HOME` is ignored.
    ///
    /// `var` looks up an environment variable. An empty value counts as unset. Returns `None`
    /// when neither variable gives a directory.
    pub fn standalone_dir_from(&self, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        let set = |key: &str| var(key).filter(|value| !value.is_empty());
        if let Some(dir) = set(&self.dir_variable()) {
            return Some(PathBuf::from(dir));
        }
        let home = set("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".local/share")
                .join(self.program_name()),
        )
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for ToolName {
    type Err = ToolNameError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::new(name)
    }
}

impl AsRef<str> for ToolName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ToolNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const RULE: &str = "a Tool Name matches [a-z][a-z0-9]* and is at most 16 bytes";
        match self {
            Self::Empty => write!(f, "the Tool Name is empty: {RULE}"),
            Self::TooLong { bytes } => write!(f, "the Tool Name is {bytes} bytes long: {RULE}"),
            Self::InvalidStart(c) => write!(f, "the Tool Name starts with {c:?}: {RULE}"),
            Self::InvalidCharacter(c) => write!(f, "the Tool Name contains {c:?}: {RULE}"),
        }
    }
}

impl std::error::Error for ToolNameError {}
