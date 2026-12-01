//! What the CLI and the daemon say to each other. The CLI is the only supported client, so this
//! is no public contract; an incompatible change raises the protocol number.
pub(crate) mod agents;
pub(crate) mod inbox;
pub(crate) mod read;
pub(crate) mod register;
pub(crate) mod send;
pub(crate) mod status;

use serde::{Serialize, de::DeserializeOwned};

/// Headers on every request and every answer. They must keep their meaning in every protocol.
pub(crate) const PROTOCOL_HEADER: &str = "x-broker-protocol";
pub(crate) const COMMIT_HEADER: &str = "x-broker-commit";

/// One kind of request, its answer, and whether it can change anything.
pub(crate) trait Operation: Serialize + DeserializeOwned {
    const PATH: &'static str;
    type Answer: Serialize + DeserializeOwned;

    /// The check to make if the answer was lost, for an operation that changes something.
    fn check_if_lost(&self) -> Option<String> {
        None
    }
}
