use super::Operation;
use crate::build::Build;
use serde::{Deserialize, Serialize};

/// Asks which daemon this is.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Status {}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DaemonStatus {
    pub(crate) build: Build,
    /// When it started, in milliseconds since the Unix epoch.
    pub(crate) started: i64,
    pub(crate) directory: String,
}

impl Operation for Status {
    const PATH: &'static str = "/status";
    type Answer = DaemonStatus;
}
