//! Which broker this is.
use forge_tool_contract::{CONTRACT_VERSION, Identity};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The broker's Tool Name.
const NAME: &str = "broker";

/// Raised on every incompatible change to what the CLI and the daemon say to each other.
const PROTOCOL: u32 = 1;

/// Stands for the commit when the build could not tell it.
pub(crate) const UNKNOWN: &str = "unknown";

/// Facts that tell one broker build from another.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Build {
    /// The broker's own version.
    pub version: String,
    /// Source commit the binary was built from.
    pub commit: String,
    /// Whether the checkout it was built from had uncommitted changes.
    pub dirty: bool,
    /// What it speaks over the socket. CLI and daemon must have the same number.
    pub protocol: u32,
    /// The database schema it uses.
    pub schema: u32,
}

impl Build {
    /// The build this code was compiled as.
    #[must_use]
    pub fn current() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            commit: env!("FORGE_BROKER_BUILD_COMMIT").to_owned(),
            // The build script allows only these two words.
            dirty: matches!(env!("FORGE_BROKER_BUILD_DIRTY").as_bytes(), b"true"),
            protocol: PROTOCOL,
            schema: crate::store::SCHEMA,
        }
    }

    /// What `contract identity` prints and the status query answers.
    pub(crate) fn identity(&self) -> Identity {
        Identity {
            name: NAME.to_owned(),
            version: self.version.clone(),
            commit: self.commit.clone(),
            dirty: self.dirty,
            contract: CONTRACT_VERSION,
        }
    }

    /// The commit as it is shown to people and agents.
    pub(crate) fn short_commit(&self) -> &str {
        short(&self.commit)
    }
}

/// Shortens a commit, leaving anything that is not one alone.
pub(crate) fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

impl fmt::Display for Build {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}  {}  protocol {}  schema {}",
            self.version,
            self.short_commit(),
            self.protocol,
            self.schema
        )
    }
}
