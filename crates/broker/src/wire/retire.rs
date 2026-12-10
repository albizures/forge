//! Retiring the Agent that holds a Name. Only the Operator does it.
use super::Operation;
use serde::{Deserialize, Serialize};

/// Retires the Agent that holds this Name, which frees it.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Retire {
    pub(crate) name: String,
}

impl Operation for Retire {
    const PATH: &'static str = "/retire";
    type Answer = RetiredAgent;

    fn check_if_lost(&self) -> Option<String> {
        Some(format!(
            "forge-broker agents {} --retired; it shows the Agent Retired if it was.",
            self.name
        ))
    }
}

/// The Agent that was Retired, and when.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RetiredAgent {
    pub(crate) name: String,
    pub(crate) retired_at: i64,
}
