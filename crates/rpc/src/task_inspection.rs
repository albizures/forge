//! Allowlisted Task activity contract; excludes profiles and resource IDs.
pub use forge_app::task_inspection::StackInspection;
use forge_app::task_inspection::TaskActivity;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TaskActivityResponse {
    pub stack: Option<StackInspection>,
}

impl From<TaskActivity> for TaskActivityResponse {
    fn from(value: TaskActivity) -> Self {
        Self { stack: value.stack }
    }
}
