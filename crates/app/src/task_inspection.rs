//! Persisted Task activity, independent of Record lifecycle and provider observations.
use crate::{Application, RegistrationError};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskActivity {
    pub stack: Option<StackInspection>,
}

/// Exact persisted lineage, not a fresh Git/hosting observation.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct StackInspection {
    pub predecessor: Option<u64>,
    pub expected_commit: Option<String>,
    pub verified_predecessor_commit: Option<String>,
    pub problem: Option<String>,
}

impl Application {
    /// Read persisted facts only. No reconciliation, Git or provider operations.
    /// # Errors
    /// Returns scope, configuration and storage errors without inventing absence.
    pub fn task_activity(&self, record_id: u64) -> Result<TaskActivity, RegistrationError> {
        self.show_record(record_id)?;
        self.records.task_activity(record_id)
    }
}
