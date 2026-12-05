//! The contract's JSON shapes: the identity a Tool prints and the status answer it serves.
//!
//! Field names and order follow `docs/tool-contract.md`. Reading ignores unknown fields, so a
//! Tool may add fields of its own; every documented field is required.

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

/// What `forge-<name> contract identity` prints.
///
/// Equality compares the five documented fields; fields a Tool adds are dropped on read.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Identity {
    /// The Tool Name. Kept as the string the Tool printed; check it with
    /// [`ToolName::new`](crate::ToolName::new).
    pub name: String,
    /// The Tool's own version.
    pub version: String,
    /// The full git hash the build was made from.
    pub commit: String,
    /// Whether the build's checkout had uncommitted changes.
    pub dirty: bool,
    /// The Tool Contract version this build implements.
    pub contract: u32,
}

/// The body of the `200` answer to the status query.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Status {
    /// Exactly what `contract identity` prints.
    pub identity: Identity,
    /// When this run of the daemon started, in milliseconds since the Unix epoch.
    pub started: u64,
}

/// The identity keys every contract version keeps, `name` and `contract`: enough to refuse an
/// unsupported version before reading the fields that version may have changed.
#[derive(Deserialize)]
pub(crate) struct StableIdentity {
    /// Required, like in every version, but not read.
    #[serde(rename = "name")]
    _name: IgnoredAny,
    pub(crate) contract: u32,
}

/// The part of the status answer every contract version keeps: the `identity` wrapper.
#[derive(Deserialize)]
pub(crate) struct StableStatus {
    pub(crate) identity: StableIdentity,
}
