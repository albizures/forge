//! What the CLI and the daemon say to each other: HTTP/1.1 with JSON bodies, one operation per
//! path. The CLI is the only supported client, so this is no public contract; an incompatible
//! change raises the protocol number.
pub(crate) mod index;
pub(crate) mod memory;
pub(crate) mod project;
pub(crate) mod status;

use serde::{Serialize, de::DeserializeOwned};

/// Headers on every request and every answer. They must keep their meaning in every protocol.
pub(crate) const PROTOCOL_HEADER: &str = "x-memory-protocol";
pub(crate) const COMMIT_HEADER: &str = "x-memory-commit";

/// One kind of request and its answer.
pub(crate) trait Operation: Serialize + DeserializeOwned {
    const PATH: &'static str;
    type Answer: Serialize + DeserializeOwned;
}
