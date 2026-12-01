use super::Operation;
use crate::identity::Vendor;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Agents {
    pub(crate) name: Option<String>,
    /// Whether to list Retired Agents too.
    pub(crate) retired: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct AgentRow {
    pub(crate) name: String,
    pub(crate) vendor: Vendor,
    pub(crate) directory: String,
    pub(crate) last_seen: i64,
}

impl Operation for Agents {
    const PATH: &'static str = "/agents";
    const CHECK_IF_LOST: Option<&'static str> = None;
    type Answer = Vec<AgentRow>;
}
