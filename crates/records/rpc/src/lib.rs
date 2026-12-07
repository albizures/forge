//! Shared JSON-RPC wire contract ownership boundary.

mod checkout;
pub use checkout::*;
mod daemon;
pub use daemon::*;

mod workspaces;
pub use workspaces::*;
mod record_selection;
pub use forge_records_app::checks::{Check, CurrentVerdict, Label, NewCheck, Verdict};
pub use forge_records_app::findings::{
    Finding, FindingAction, FindingActivity, FindingNote, FindingState, RecordNotes,
};
/// The id rule that Workspace Ids and Slugs follow, which the CLI also checks in Workspace Markers.
pub use forge_records_app::follows_the_rule;
pub use record_selection::*;

use forge_records_app::{
    Project, Record, RecordComment, RecordRelationshipKind, RecordStatus, RecordUpdate,
    RecordUpdateKind, RegistrationError,
};
use jsonrpsee::{core::RpcResult, proc_macros::rpc};
use serde::{Deserialize, Serialize};

/// Projects of the selected Workspace. A `project` names one by Project Reference or by its
/// Slug in the selected Workspace.
#[rpc(client, server, namespace = "project")]
pub trait ProjectApi {
    #[method(name = "add")]
    async fn add(
        &self,
        request: SelectedRecordRequest<ProjectAddRequest>,
    ) -> RpcResult<ProjectResponse>;
    #[method(name = "list")]
    async fn list(
        &self,
        request: SelectedRecordRequest<ProjectListRequest>,
    ) -> RpcResult<ProjectListResponse>;
    #[method(name = "edit")]
    async fn edit(
        &self,
        request: SelectedRecordRequest<ProjectEditRequest>,
    ) -> RpcResult<ProjectResponse>;
    #[method(name = "remove")]
    async fn remove(
        &self,
        request: SelectedRecordRequest<ProjectRemoveRequest>,
    ) -> RpcResult<ProjectRemoved>;
}
#[rpc(client, server, namespace = "record")]
pub trait RecordApi {
    #[method(name = "openInitiative")]
    async fn open_initiative(
        &self,
        request: SelectedRecordRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "ready")]
    async fn ready(
        &self,
        request: SelectedRecordRequest<ReadyRecordsRequest>,
    ) -> RpcResult<ReadyRecordsResponse>;
    #[method(name = "open")]
    async fn open(
        &self,
        request: SelectedRecordRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "openSpec")]
    async fn open_spec(
        &self,
        request: SelectedRecordRequest<OpenSpecRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "checkAdd")]
    async fn check_add(&self, request: SelectedRecordRequest<CheckAddRequest>) -> RpcResult<Check>;
    #[method(name = "checkDelete")]
    async fn check_delete(&self, request: SelectedRecordRequest<NoteIdRequest>)
    -> RpcResult<Check>;
    #[method(name = "checkList")]
    async fn check_list(
        &self,
        request: SelectedRecordRequest<CheckListRequest>,
    ) -> RpcResult<Vec<Check>>;
    #[method(name = "findingRaise")]
    async fn finding_raise(
        &self,
        request: SelectedRecordRequest<FindingRaiseRequest>,
    ) -> RpcResult<Finding>;
    #[method(name = "findingResolve")]
    async fn finding_resolve(
        &self,
        request: SelectedRecordRequest<FindingChangeRequest>,
    ) -> RpcResult<Finding>;
    #[method(name = "findingReopen")]
    async fn finding_reopen(
        &self,
        request: SelectedRecordRequest<FindingChangeRequest>,
    ) -> RpcResult<Finding>;
    #[method(name = "findingList")]
    async fn finding_list(
        &self,
        request: SelectedRecordRequest<FindingListRequest>,
    ) -> RpcResult<Vec<Finding>>;
    #[method(name = "openTask")]
    async fn open_task(
        &self,
        request: SelectedRecordRequest<OpenTaskRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "openWayfinder")]
    async fn open_wayfinder(
        &self,
        request: SelectedRecordRequest<OpenWayfinderRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "openTaskUnderSpec")]
    async fn open_task_under_spec(
        &self,
        request: SelectedRecordRequest<OpenTaskUnderSpecRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "openTaskUnderWayfinder")]
    async fn open_task_under_wayfinder(
        &self,
        request: SelectedRecordRequest<OpenTaskUnderWayfinderRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "openGrillingUnderWayfinder")]
    async fn open_grilling_under_wayfinder(
        &self,
        request: SelectedRecordRequest<OpenGrillingUnderWayfinderRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "show")]
    async fn show(
        &self,
        request: SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "list")]
    async fn list(
        &self,
        request: SelectedRecordRequest<ListRecordsRequest>,
    ) -> RpcResult<ListRecordsResponse>;
    #[method(name = "edit")]
    async fn edit(
        &self,
        request: SelectedRecordRequest<EditRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "start")]
    async fn start(
        &self,
        request: SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "done")]
    async fn done(
        &self,
        request: SelectedRecordRequest<DoneRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "reopen")]
    async fn reopen(
        &self,
        request: SelectedRecordRequest<ReopenRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "relate")]
    async fn relate(
        &self,
        request: SelectedRecordRequest<RelateRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "unrelate")]
    async fn unrelate(
        &self,
        request: SelectedRecordRequest<RelateRecordRequest>,
    ) -> RpcResult<RecordResponse>;
    #[method(name = "updates")]
    async fn updates(
        &self,
        request: SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ListRecordUpdatesResponse>;
    #[method(name = "comment")]
    async fn comment(
        &self,
        request: SelectedRecordRequest<AddRecordCommentRequest>,
    ) -> RpcResult<RecordCommentResponse>;
    #[method(name = "comments")]
    async fn comments(
        &self,
        request: SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ListRecordCommentsResponse>;
    #[method(name = "commentDelete")]
    async fn comment_delete(
        &self,
        request: SelectedRecordRequest<DeleteRecordCommentRequest>,
    ) -> RpcResult<()>;
}

/// Adds a Check to any Record.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckAddRequest {
    pub record: u64,
    pub check: NewCheck,
}
/// Names one Check by its ID.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoteIdRequest {
    pub id: u64,
}
/// Lists a Record's Checks, newest first.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckListRequest {
    pub record: u64,
}
/// Raises a Finding on any Record.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FindingRaiseRequest {
    pub record: u64,
    pub note: FindingNote,
}
/// Resolves or reopens one Finding, with an explanation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FindingChangeRequest {
    pub id: u64,
    pub note: FindingNote,
}
/// Lists a Record's Findings, newest first, optionally only Open ones.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FindingListRequest {
    pub record: u64,
    #[serde(default)]
    pub open: bool,
}

/// Registers a Slug in the selected Workspace, with an optional Remote URL kept as typed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectAddRequest {
    pub slug: String,
    #[serde(default)]
    pub remote_url: Option<String>,
}
/// Lists the selected Workspace's Projects.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectListRequest {}
/// Sets the Remote URL, or clears it with `null`. Nothing else of a Project changes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectEditRequest {
    pub project: String,
    pub remote_url: Option<String>,
}
/// Removes a Project no Record has in its Project Scope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRemoveRequest {
    pub project: String,
}
/// A Project: its Project Reference, Workspace, Slug and Remote URL (`null` when there is none).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectResponse {
    pub reference: String,
    pub workspace: String,
    pub slug: String,
    pub remote_url: Option<String>,
}
impl From<Project> for ProjectResponse {
    fn from(project: Project) -> Self {
        Self {
            reference: project.reference(),
            workspace: project.workspace_id,
            slug: project.slug,
            remote_url: project.remote_url,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectListResponse {
    pub projects: Vec<ProjectResponse>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectRemoved {
    pub reference: String,
    pub removed: bool,
}

/// Opens a Record. An empty `project_slugs` explicitly represents no Projects.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenRecordRequest {
    pub body: String,
    pub project_scope: ProjectScopeRequest,
    pub generated_by_ids: Vec<u64>,
}
/// Opens a Spec with its required single-Project scope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenSpecRequest {
    pub body: String,
    pub project_slug: String,
    pub generated_by_ids: Vec<u64>,
}
/// Opens a Wayfinder with zero or more Projects in its selected Workspace.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenWayfinderRequest {
    pub body: String,
    pub project_scope: ProjectScopeRequest,
    pub generated_by_ids: Vec<u64>,
}
/// Opens a standalone Task with an optional single-Project scope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenTaskRequest {
    pub body: String,
    pub project_slug: Option<String>,
    pub generated_by_ids: Vec<u64>,
}
/// Opens a Task under a Spec, inheriting its scope atomically.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenTaskUnderSpecRequest {
    pub body: String,
    pub spec_id: u64,
    pub generated_by_ids: Vec<u64>,
}
/// Opens a Task under a Wayfinder with an optional selected Project.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenTaskUnderWayfinderRequest {
    pub body: String,
    pub wayfinder_id: u64,
    pub project_slug: Option<String>,
    pub generated_by_ids: Vec<u64>,
}
/// Opens a Grilling under a Wayfinder, inheriting its scope unless a subset is selected.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenGrillingUnderWayfinderRequest {
    pub body: String,
    pub wayfinder_id: u64,
    pub project_scope: Option<ProjectScopeRequest>,
    pub generated_by_ids: Vec<u64>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectScopeRequest {
    pub project_slugs: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecordIdRequest {
    pub id: u64,
}
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct ReadyRecordsRequest {
    pub planning: bool,
    pub include_hitl: bool,
    pub blocked: bool,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReadyRecordResponse {
    pub record: RecordResponse,
    /// Direct prerequisites that are not Done.
    pub blocked_by: Vec<u64>,
    /// The parent Spec while it is Open, else null.
    pub open_parent_spec: Option<u64>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReadyRecordsResponse {
    pub records: Vec<ReadyRecordResponse>,
}

/// Optional Record discovery filters. Both filters combine with AND.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ListRecordsRequest {
    pub project_slug: Option<String>,
    pub status: Option<String>,
    pub record_type: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ListRecordsResponse {
    pub records: Vec<RecordResponse>,
}
/// Record Update Log response ordered newest first.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ListRecordUpdatesResponse {
    pub updates: Vec<RecordUpdateResponse>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AddRecordCommentRequest {
    pub record_id: u64,
    pub body: String,
    pub author: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DeleteRecordCommentRequest {
    pub record_id: u64,
    pub comment_id: u64,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ListRecordCommentsResponse {
    pub comments: Vec<RecordCommentResponse>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecordCommentResponse {
    pub id: u64,
    pub created_at_millis: u64,
    pub author: Option<String>,
    pub body: String,
}
impl From<RecordComment> for RecordCommentResponse {
    fn from(comment: RecordComment) -> Self {
        Self {
            id: comment.id.0,
            created_at_millis: comment.created_at_millis,
            author: comment.author,
            body: comment.body,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecordUpdateResponse {
    /// Historical Execution Mode changes only.
    pub from_mode: Option<String>,
    pub to_mode: Option<String>,
    pub mode_actor: Option<String>,
    pub mode_message: Option<String>,
    /// The explanation of a reopen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The Completion Resolution a reopen cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_resolution: Option<String>,
    pub id: u64,
    pub created_at_millis: u64,
    pub kind: String,
    pub from_status: Option<String>,
    pub to_status: Option<String>,
    pub related_record_id: Option<u64>,
    pub relationship_kind: Option<String>,
    pub comment_id: Option<u64>,
    pub assessment_id: Option<u64>,
    pub finding_activity_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding_id: Option<u64>,
    /// A Checkout entry's old and new values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<CheckoutUpdateResponse>,
}
impl From<RecordUpdate> for RecordUpdateResponse {
    fn from(update: RecordUpdate) -> Self {
        let mut response = Self {
            from_mode: None,
            to_mode: None,
            mode_actor: None,
            mode_message: None,
            message: None,
            previous_resolution: None,
            id: update.id.0,
            created_at_millis: update.created_at_millis,
            kind: String::new(),
            from_status: None,
            to_status: None,
            related_record_id: None,
            relationship_kind: None,
            comment_id: None,
            assessment_id: None,
            finding_activity_id: None,
            check_id: None,
            finding_id: None,
            checkout: None,
        };
        (response.check_id, response.finding_id) = note_ids(&update.kind);
        response.checkout = checkout_update(&update.kind);
        let kind = match update.kind {
            RecordUpdateKind::ExecutionModeChanged {
                from,
                to,
                actor,
                message,
            } => {
                response.from_mode = Some(from);
                response.to_mode = Some(to);
                response.mode_actor = Some(actor);
                response.mode_message = Some(message);
                "execution-mode-changed"
            }
            RecordUpdateKind::Reopened {
                from,
                message,
                previous_resolution,
            } => {
                response.from_status = Some(record_status_name(from));
                response.to_status = Some(record_status_name(RecordStatus::Open));
                response.message = Some(message);
                response.previous_resolution = previous_resolution;
                "reopened"
            }
            RecordUpdateKind::FindingActivity { activity_id } => {
                response.finding_activity_id = Some(activity_id);
                "finding-activity"
            }
            RecordUpdateKind::CheckInvalidated { assessment_id } => {
                response.assessment_id = Some(assessment_id);
                "check-invalidated"
            }
            RecordUpdateKind::CheckAssessed { assessment_id } => {
                response.assessment_id = Some(assessment_id);
                "check-assessed"
            }
            RecordUpdateKind::CheckAdded { .. } => "check-added",
            RecordUpdateKind::CheckDeleted { .. } => "check-deleted",
            RecordUpdateKind::FindingRaised { .. } => "finding-raised",
            RecordUpdateKind::FindingResolved { .. } => "finding-resolved",
            RecordUpdateKind::FindingReopened { .. } => "finding-reopened",
            RecordUpdateKind::Created => "created",
            RecordUpdateKind::BodyEdited => "body-edited",
            RecordUpdateKind::StatusTransition { from, to } => {
                response.from_status = Some(record_status_name(from));
                response.to_status = Some(record_status_name(to));
                "status-transition"
            }
            RecordUpdateKind::RelationshipAdded {
                related_record_id,
                relationship_kind,
            } => {
                response.related_record_id = Some(related_record_id);
                response.relationship_kind = relationship_kind.map(record_relationship_kind_name);
                "relationship-added"
            }
            RecordUpdateKind::RelationshipRemoved {
                related_record_id,
                relationship_kind,
            } => {
                response.related_record_id = Some(related_record_id);
                response.relationship_kind = relationship_kind.map(record_relationship_kind_name);
                "relationship-removed"
            }
            RecordUpdateKind::CommentAdded { comment_id } => {
                response.comment_id = Some(comment_id.0);
                "comment-added"
            }
            RecordUpdateKind::CommentDeleted { comment_id } => {
                response.comment_id = Some(comment_id.0);
                "comment-deleted"
            }
            RecordUpdateKind::Checkout { .. } => "checkout",
        };
        response.kind = kind.into();
        response
    }
}
/// A Checkout entry's old and new values.
fn checkout_update(kind: &RecordUpdateKind) -> Option<CheckoutUpdateResponse> {
    match kind {
        RecordUpdateKind::Checkout { from, to } => Some(CheckoutUpdateResponse {
            from: from.clone().map(Into::into),
            to: to.clone().map(Into::into),
        }),
        _ => None,
    }
}
/// The Check or Finding an Update names, if it is a note write.
fn note_ids(kind: &RecordUpdateKind) -> (Option<u64>, Option<u64>) {
    match *kind {
        RecordUpdateKind::CheckAdded { check_id } | RecordUpdateKind::CheckDeleted { check_id } => {
            (Some(check_id), None)
        }
        RecordUpdateKind::FindingRaised { finding_id }
        | RecordUpdateKind::FindingResolved { finding_id }
        | RecordUpdateKind::FindingReopened { finding_id } => (None, Some(finding_id)),
        _ => (None, None),
    }
}
fn record_relationship_kind_name(kind: RecordRelationshipKind) -> String {
    match kind {
        RecordRelationshipKind::ParentChild => "parent-child",
        RecordRelationshipKind::DependsOn => "depends-on",
        RecordRelationshipKind::WaitsFor => "waits-for",
        RecordRelationshipKind::GeneratedBy => "generated-by",
        RecordRelationshipKind::Initiative => "initiative",
    }
    .into()
}

fn record_type_name(record_type: forge_records_app::RecordType) -> String {
    match record_type {
        forge_records_app::RecordType::Generic => "generic",
        forge_records_app::RecordType::Spec => "spec",
        forge_records_app::RecordType::Task => "task",
        forge_records_app::RecordType::Wayfinder => "wayfinder",
        forge_records_app::RecordType::Grilling => "grilling",
        forge_records_app::RecordType::Initiative => "initiative",
    }
    .into()
}
fn record_status_name(status: RecordStatus) -> String {
    match status {
        RecordStatus::Open => "open",
        RecordStatus::InProgress => "in_progress",
        RecordStatus::Done => "done",
    }
    .into()
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EditRecordRequest {
    pub id: u64,
    pub body: String,
}
/// Completes an Open or In Progress Record. A resolution is required from Open.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DoneRecordRequest {
    pub id: u64,
    pub completion_resolution: Option<String>,
}
/// Returns an In Progress or Done Record to Open, with a required explanation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReopenRecordRequest {
    pub id: u64,
    pub message: String,
}
/// Links or unlinks a typed directional Record Relationship.
/// `waits-for` is the only prerequisite kind; `builds-on`, `depends-on` and
/// `ordering-only-depends-on` are refused with an error naming `waits-for`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RelateRecordRequest {
    pub from_id: u64,
    pub to_id: u64,
    pub kind: String,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecordRelationshipResponse {
    pub kind: String,
    pub from_id: u64,
    pub to_id: u64,
    pub parent_id: u64,
    pub child_id: u64,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordResponse {
    /// A past forced completion, kept as history; absent for ordinary completions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forced_completion: Option<forge_records_app::completion::ForcedCompletion>,
    /// The current verdict per Check name; present on `show` and `done`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<CurrentVerdict>>,
    /// How many Findings are Open; present on `show` and `done`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_findings: Option<u64>,
    pub workspace_id: String,
    pub id: u64,
    pub record_type: String,
    pub body: String,
    pub project_scope: ProjectScopeRequest,
    pub status: String,
    pub completion_resolution: Option<String>,
    pub relationships: Vec<RecordRelationshipResponse>,
    /// A Task's Checkout, or `null`.
    pub checkout: Option<CheckoutResponse>,
}
impl From<Record> for RecordResponse {
    fn from(record: Record) -> Self {
        Self {
            forced_completion: None,
            checks: None,
            open_findings: None,
            workspace_id: record.workspace_id,
            id: record.id,
            record_type: record_type_name(record.record_type),
            body: record.body,
            project_scope: ProjectScopeRequest {
                project_slugs: record.project_slugs,
            },
            status: record_status_name(record.status),
            completion_resolution: record.completion_resolution,
            relationships: record
                .relationships
                .into_iter()
                .map(|relationship| RecordRelationshipResponse {
                    kind: record_relationship_kind_name(relationship.kind),
                    from_id: relationship.from_id,
                    to_id: relationship.to_id,
                    parent_id: relationship.parent_id,
                    child_id: relationship.child_id,
                })
                .collect(),
            checkout: record.checkout.map(Into::into),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RegistrationErrorResponse {
    pub code: String,
    pub message: String,
}
impl From<RegistrationError> for RegistrationErrorResponse {
    fn from(error: RegistrationError) -> Self {
        Self {
            code: error.code.into(),
            message: error.message,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn done_has_no_force_field() {
        let error = serde_json::from_value::<super::DoneRecordRequest>(
            serde_json::json!({"id": 1, "completion_resolution": "Obsolete", "force": true}),
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("unknown field `force`"),
            "{error}"
        );
    }
}
