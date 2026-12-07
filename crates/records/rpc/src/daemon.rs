//! Which forge-records build this is, and what its daemon says about itself.
use forge_tool_contract::{CONTRACT_VERSION, Identity};
use jsonrpsee::{core::RpcResult, proc_macros::rpc};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The Tool Name.
pub const NAME: &str = "records";

/// Raised on every incompatible change to what the CLI and the daemon say to each other.
pub const PROTOCOL: u32 = 1;

/// Headers on every request to the daemon and every answer from it. They keep their meaning in
/// every protocol, so that a CLI and a daemon of different builds can tell which is older.
pub const PROTOCOL_HEADER: &str = "x-records-protocol";
pub const COMMIT_HEADER: &str = "x-records-commit";

/// The path of the JSON-RPC endpoint on the daemon's socket.
pub const RPC_PATH: &str = "/rpc";

/// Facts that tell one build from another. Plain data: the `forge-records` binary fills it in,
/// so that the CLI library needs neither its build script nor the store.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Build {
    /// The crate's own version.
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
    /// What `contract identity` prints and the status query answers.
    #[must_use]
    pub fn identity(&self) -> Identity {
        Identity {
            name: NAME.to_owned(),
            version: self.version.clone(),
            commit: self.commit.clone(),
            dirty: self.dirty,
            contract: CONTRACT_VERSION,
        }
    }

    /// The commit as it is shown to people and agents.
    #[must_use]
    pub fn short_commit(&self) -> &str {
        short(&self.commit)
    }
}

/// Shortens a commit, leaving anything that is not one alone.
#[must_use]
pub fn short(commit: &str) -> &str {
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

/// What `daemon status` shows of the daemon.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DaemonStatus {
    pub build: Build,
    /// When it started, in milliseconds since the Unix epoch.
    pub started: i64,
    /// The directory holding its socket, lock and database.
    pub directory: String,
}

#[rpc(client, server, namespace = "daemon")]
pub trait DaemonApi {
    /// Which daemon this is, since when, and where.
    #[method(name = "status")]
    async fn status(&self) -> RpcResult<DaemonStatus>;
}

#[cfg(test)]
mod tests {
    use super::Build;

    #[test]
    fn a_build_shows_its_version_short_commit_protocol_and_schema() {
        let build = Build {
            version: "0.1.0".into(),
            commit: "0123456789abcdef".into(),
            dirty: false,
            protocol: 1,
            schema: 1,
        };
        assert_eq!(build.to_string(), "0.1.0  0123456  protocol 1  schema 1");
        assert_eq!(
            serde_json::to_string(&build.identity()).unwrap(),
            r#"{"name":"records","version":"0.1.0","commit":"0123456789abcdef","dirty":false,"contract":1}"#
        );
    }
}
