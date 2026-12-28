use forge_records_app::project_scope::ProjectScopeChanged;
use serde::{Deserialize, Serialize};

/// Names a Record and one Project, by its Project Id, to change the Record's Project Scope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordProjectRequest {
    pub record: u64,
    pub project: String,
}

/// The Record's Project Scope after a change, and whether it changed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectScopeChangedResponse {
    pub record: u64,
    pub record_type: String,
    pub project_scope: Vec<String>,
    pub changed: bool,
}
impl From<ProjectScopeChanged> for ProjectScopeChangedResponse {
    fn from(changed: ProjectScopeChanged) -> Self {
        let record = changed.record;
        Self {
            record: record.id,
            record_type: record.record_type.as_str().into(),
            project_scope: record.project_scope.into_iter().map(Into::into).collect(),
            changed: changed.changed,
        }
    }
}
