//! Retiring the Participant that holds a Name. Only the Operator does it.
use super::Operation;
use serde::{Deserialize, Serialize};

/// Retires the Participant that holds this Name, which frees it.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Retire {
    pub(crate) name: String,
}

impl Operation for Retire {
    const PATH: &'static str = "/retire";
    type Answer = RetiredParticipant;

    fn check_if_lost(&self) -> Option<String> {
        Some(format!(
            "forge-broker participants {} --retired; it shows the Participant Retired if it was.",
            self.name
        ))
    }
}

/// The Participant that was Retired, and when.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RetiredParticipant {
    pub(crate) name: String,
    pub(crate) retired_at: i64,
}
