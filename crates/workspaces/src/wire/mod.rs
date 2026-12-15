//! What the CLI and the daemon say to each other: HTTP/1.1 with JSON bodies, one operation per
//! path. The CLI is the only supported client, so this is no public contract; an incompatible
//! change raises the protocol number.
pub(crate) mod doctor;
pub(crate) mod here;
pub(crate) mod project;
pub(crate) mod recover;
pub(crate) mod root_link;
pub(crate) mod scope;
pub(crate) mod status;
pub(crate) mod workspace;
pub(crate) mod worktree;

use serde::{Serialize, de::DeserializeOwned};

/// Headers on every request and every answer. They must keep their meaning in every protocol.
pub(crate) const PROTOCOL_HEADER: &str = "x-workspaces-protocol";
pub(crate) const COMMIT_HEADER: &str = "x-workspaces-commit";

/// One kind of request and its answer. Each is safe to send again, because the CLI retries one
/// whose answer was lost.
pub(crate) trait Operation: Serialize + DeserializeOwned {
    const PATH: &'static str;
    type Answer: Serialize + DeserializeOwned;
}
