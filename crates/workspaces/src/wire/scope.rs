//! Where a request comes from, which selects its Workspace.
use serde::{Deserialize, Serialize};

/// Sent with every request that acts in a Workspace. The daemon picks the Workspace from it with
/// the selector rules.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Scope {
    /// The caller's working directory, canonical and absolute.
    pub(crate) cwd: String,
    /// `--workspace`, as the caller gave it.
    pub(crate) workspace: Option<String>,
}
