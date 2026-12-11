//! The Principals whose Identity Tokens broker refuses. Only the Operator manages them.
use super::Operation;
use serde::{Deserialize, Serialize};

/// Blocks a Principal, whether or not its tokens have been seen.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct BlockAdd {
    pub(crate) principal: String,
}

impl Operation for BlockAdd {
    const PATH: &'static str = "/block/add";
    type Answer = Blocked;

    fn check_if_lost(&self) -> Option<String> {
        Some("forge-broker block list --operator; it shows the Principal if it was Blocked.".into())
    }
}

/// Lifts a Principal's block.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct BlockRemove {
    pub(crate) principal: String,
}

impl Operation for BlockRemove {
    const PATH: &'static str = "/block/remove";
    type Answer = Blocked;

    fn check_if_lost(&self) -> Option<String> {
        Some(
            "forge-broker block list --operator; it no longer shows the Principal if the block was lifted."
                .into(),
        )
    }
}

/// Lists the Blocked Principals, oldest block first.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct BlockList {}

impl Operation for BlockList {
    const PATH: &'static str = "/block/list";
    type Answer = Vec<Blocked>;
}

/// A Blocked Principal.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Blocked {
    pub(crate) principal: String,
    pub(crate) blocked_at: i64,
}
