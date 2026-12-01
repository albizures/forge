use super::Operation;
use crate::build::Build;
use serde::{Deserialize, Serialize};

/// Asks which daemon this is.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Status {}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DaemonStatus {
    pub(crate) build: Build,
    /// When it started.
    pub(crate) started: i64,
    pub(crate) directory: String,
}

impl Operation for Status {
    const PATH: &'static str = "/status";
    const CHECK_IF_LOST: Option<&'static str> = None;
    type Answer = DaemonStatus;
}
