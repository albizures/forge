//! Shared JSON-RPC wire contract ownership boundary.

mod checkout;
pub use checkout::*;
mod daemon;
pub use daemon::*;
mod project_scope;
pub use project_scope::*;
mod scheme;
pub use scheme::*;

pub use forge_records_app::checks::{Check, CurrentVerdict, NewCheck, Verdict};
pub use forge_records_app::findings::{
    Finding, FindingAction, FindingActivity, FindingNote, FindingState, RecordNotes,
};
use forge_records_app::{
    Project, ProjectAdded, Record, RecordComment, RecordStatus, RecordUpdate, RecordUpdateKind,
    RegistrationError,
};
use jsonrpsee::{core::RpcResult, proc_macros::rpc};
use serde::{Deserialize, Serialize};

/// Projects, each named by its Project Id.
#[rpc(client, server, namespace = "project")]
pub trait ProjectApi {
    /// Registers the id; an exact repeat answers `added: false`.
    #[method(name = "add")]
    async fn add(&self, request: ProjectAddRequest) -> RpcResult<ProjectAddedResponse>;
    #[method(name = "list")]
    async fn list(&self) -> RpcResult<ProjectListResponse>;
    #[method(name = "edit")]
    async fn edit(&self, request: ProjectEditRequest) -> RpcResult<ProjectResponse>;
    #[method(name = "remove")]
    async fn remove(&self, request: ProjectRemoveRequest) -> RpcResult<ProjectRemoved>;
}
/// Records. A request names Projects by their ids, and a Record, a Check or a Finding by its own.
#[rpc(client, server, namespace = "record")]
pub trait RecordApi {
    #[method(name = "ready")]
    async fn ready(&self, request: ReadyRecordsRequest) -> RpcResult<ReadyRecordsResponse>;
    /// Opens a Record of any type, under a parent or not.
    #[method(name = "open")]
    async fn open(&self, request: OpenRecordRequest) -> RpcResult<RecordResponse>;
    #[method(name = "checkAdd")]
    async fn check_add(&self, request: CheckAddRequest) -> RpcResult<Check>;
    #[method(name = "checkDelete")]
    async fn check_delete(&self, request: NoteIdRequest) -> RpcResult<Check>;
    #[method(name = "checkList")]
    async fn check_list(&self, request: CheckListRequest) -> RpcResult<Vec<Check>>;
    #[method(name = "findingRaise")]
    async fn finding_raise(&self, request: FindingRaiseRequest) -> RpcResult<Finding>;
    #[method(name = "findingResolve")]
    async fn finding_resolve(&self, request: FindingChangeRequest) -> RpcResult<Finding>;
    #[method(name = "findingReopen")]
    async fn finding_reopen(&self, request: FindingChangeRequest) -> RpcResult<Finding>;
    #[method(name = "findingList")]
    async fn finding_list(&self, request: FindingListRequest) -> RpcResult<Vec<Finding>>;
    #[method(name = "show")]
    async fn show(&self, request: RecordIdRequest) -> RpcResult<RecordResponse>;
    #[method(name = "list")]
    async fn list(&self, request: ListRecordsRequest) -> RpcResult<ListRecordsResponse>;
    #[method(name = "edit")]
    async fn edit(&self, request: EditRecordRequest) -> RpcResult<RecordResponse>;
    #[method(name = "start")]
    async fn start(&self, request: RecordIdRequest) -> RpcResult<RecordResponse>;
    #[method(name = "done")]
    async fn done(&self, request: DoneRecordRequest) -> RpcResult<RecordResponse>;
    #[method(name = "reopen")]
    async fn reopen(&self, request: ReopenRecordRequest) -> RpcResult<RecordResponse>;
    #[method(name = "relate")]
    async fn relate(&self, request: RelateRecordRequest) -> RpcResult<RecordResponse>;
    #[method(name = "unrelate")]
    async fn unrelate(&self, request: RelateRecordRequest) -> RpcResult<RecordResponse>;
    /// Adds a Project to a Record's Project Scope; one it holds already answers `changed: false`.
    #[method(name = "projectAdd")]
    async fn project_add(
        &self,
        request: RecordProjectRequest,
    ) -> RpcResult<ProjectScopeChangedResponse>;
    /// Removes a Project from a Record's Project Scope; the answer always says `changed: true`.
    #[method(name = "projectRemove")]
    async fn project_remove(
        &self,
        request: RecordProjectRequest,
    ) -> RpcResult<ProjectScopeChangedResponse>;
    #[method(name = "updates")]
    async fn updates(&self, request: RecordIdRequest) -> RpcResult<ListRecordUpdatesResponse>;
    #[method(name = "comment")]
    async fn comment(&self, request: AddRecordCommentRequest) -> RpcResult<RecordCommentResponse>;
    #[method(name = "comments")]
    async fn comments(&self, request: RecordIdRequest) -> RpcResult<ListRecordCommentsResponse>;
    #[method(name = "commentDelete")]
    async fn comment_delete(&self, request: DeleteRecordCommentRequest) -> RpcResult<()>;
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

/// Registers a Project, with an optional Remote URL kept as typed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectAddRequest {
    pub id: String,
    #[serde(default)]
    pub remote_url: Option<String>,
}
/// Sets the Remote URL, or clears it with `null`. Nothing else of a Project changes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectEditRequest {
    pub id: String,
    pub remote_url: Option<String>,
}
/// Removes a Project no Record has in its Project Scope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRemoveRequest {
    pub id: String,
}
/// A Project: its Project Id and Remote URL (`null` when there is none).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectResponse {
    pub id: String,
    pub remote_url: Option<String>,
}
/// A Project just registered, with `added` false when the same Project was registered already.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProjectAddedResponse {
    #[serde(flatten)]
    pub project: ProjectResponse,
    pub added: bool,
}
impl From<ProjectAdded> for ProjectAddedResponse {
    fn from(value: ProjectAdded) -> Self {
        Self {
            project: value.project.into(),
            added: value.added,
        }
    }
}
impl From<Project> for ProjectResponse {
    fn from(project: Project) -> Self {
        Self {
            id: project.id.into(),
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
    /// The Project Id.
    pub project: String,
    pub removed: bool,
}

/// Opens a Record of `record_type`, which the deciding Scheme Version must declare.
///
/// Without `parent_id`, `project_scope` is required, and an empty one means no Projects. Under
/// `parent_id`, a missing `project_scope` takes the parent's whole scope. `kind`, read only with
/// `parent_id`, names the `tree` Kind of the link, needed only when more than one allows the pair.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenRecordRequest {
    pub record_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_scope: Option<Vec<String>>,
    pub body: String,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordIdRequest {
    pub id: u64,
}
/// Which Records a listing keeps, by their Project Scope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScopeFilter {
    /// Only Records whose Project Scope includes this Project, named by its Project Id.
    Project(String),
    /// Only Projectless Records: those with an empty Project Scope.
    NoProjects,
}
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReadyRecordsRequest {
    pub scope: Option<ScopeFilter>,
    pub planning: bool,
    pub include_hitl: bool,
    pub blocked: bool,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReadyRecordResponse {
    pub record: RecordResponse,
    /// Direct prerequisites that are not Done.
    pub blocked_by: Vec<u64>,
    /// The same Records as `blocked_by`, in the same order, each with its type and title.
    pub blockers: Vec<BlockerResponse>,
    /// The parent while its type is a Draft Type and it is still Open, else null.
    pub open_draft_parent: Option<DraftParentResponse>,
}
/// A direct prerequisite that is not Done, which keeps the Records waiting for it from starting.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockerResponse {
    pub id: u64,
    pub record_type: String,
    pub title: String,
}
/// An Open parent of a Draft Type, which keeps its children from starting.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DraftParentResponse {
    pub id: u64,
    pub record_type: String,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReadyRecordsResponse {
    pub records: Vec<ReadyRecordResponse>,
}

/// Optional Record discovery filters, which combine with AND.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ListRecordsRequest {
    pub scope: Option<ScopeFilter>,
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
#[serde(deny_unknown_fields)]
pub struct AddRecordCommentRequest {
    pub record_id: u64,
    pub body: String,
    pub author: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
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
    /// The type of the Record that `related_record_id` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_record_type: Option<String>,
    pub relationship_kind: Option<String>,
    pub comment_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding_id: Option<u64>,
    /// A Checkout entry's old and new values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<CheckoutUpdateResponse>,
    /// The Project a Project Scope entry names, which may be gone since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}
impl From<RecordUpdate> for RecordUpdateResponse {
    fn from(update: RecordUpdate) -> Self {
        let mut response = Self {
            message: None,
            previous_resolution: None,
            id: update.id.0,
            created_at_millis: update.created_at_millis,
            kind: String::new(),
            from_status: None,
            to_status: None,
            related_record_id: None,
            related_record_type: update
                .related_record_type
                .map(|record_type| record_type.to_string()),
            relationship_kind: None,
            comment_id: None,
            check_id: None,
            finding_id: None,
            checkout: None,
            project_id: None,
        };
        (response.check_id, response.finding_id) = note_ids(&update.kind);
        response.checkout = checkout_update(&update.kind);
        let kind = match update.kind {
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
                response.relationship_kind = relationship_kind.map(|kind| kind.as_str().to_owned());
                "relationship-added"
            }
            RecordUpdateKind::RelationshipRemoved {
                related_record_id,
                relationship_kind,
            } => {
                response.related_record_id = Some(related_record_id);
                response.relationship_kind = relationship_kind.map(|kind| kind.as_str().to_owned());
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
            RecordUpdateKind::ProjectAdded { project_id } => {
                response.project_id = Some(project_id.to_string());
                "project-added"
            }
            RecordUpdateKind::ProjectRemoved { project_id } => {
                response.project_id = Some(project_id.to_string());
                "project-removed"
            }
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

fn record_status_name(status: RecordStatus) -> String {
    match status {
        RecordStatus::Open => "open",
        RecordStatus::InProgress => "in_progress",
        RecordStatus::Done => "done",
    }
    .into()
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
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
/// `kind` is any Kind name; the deciding Scheme Version judges it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RelateRecordRequest {
    pub from_id: u64,
    pub to_id: u64,
    pub kind: String,
}
/// A link read from its dependent side: `from_id` is the child, the blocked Record, the member or
/// the generated Record. Each side has its Record Type, and its title: the first line of its Body
/// with text beyond its heading marks, or `""`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordRelationshipResponse {
    pub kind: String,
    /// `tree`, `prerequisite`, `group` or `origin`.
    pub behaviour: String,
    pub from_id: u64,
    pub from_type: String,
    pub from_title: String,
    pub to_id: u64,
    pub to_type: String,
    pub to_title: String,
}
/// A Scheme Version: the one a Record is pinned to, or one registered.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeVersionResponse {
    pub name: String,
    pub version: u32,
}

/// `default@1`.
impl std::fmt::Display for SchemeVersionResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}@{}", self.name, self.version)
    }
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
    pub id: u64,
    pub record_type: String,
    /// The Scheme Version that declares its type.
    pub scheme: SchemeVersionResponse,
    /// What its type turns on in that version, of `checks`, `findings` and `checkout`.
    pub capabilities: Vec<String>,
    pub body: String,
    pub project_scope: Vec<String>,
    pub status: String,
    pub completion_resolution: Option<String>,
    pub relationships: Vec<RecordRelationshipResponse>,
    /// Its Checkout, or `null`.
    pub checkout: Option<CheckoutResponse>,
}
impl From<Record> for RecordResponse {
    fn from(record: Record) -> Self {
        Self {
            forced_completion: None,
            checks: None,
            open_findings: None,
            id: record.id,
            record_type: record.record_type.as_str().into(),
            scheme: SchemeVersionResponse {
                name: record.scheme.name,
                version: record.scheme.version,
            },
            capabilities: record
                .declared_type
                .capabilities()
                .iter()
                .map(|capability| capability.as_str().into())
                .collect(),
            body: record.body,
            project_scope: record.project_scope.into_iter().map(Into::into).collect(),
            status: record_status_name(record.status),
            completion_resolution: record.completion_resolution,
            relationships: record
                .relationships
                .into_iter()
                .map(|relationship| RecordRelationshipResponse {
                    kind: relationship.kind.as_str().to_owned(),
                    behaviour: relationship.behaviour.as_str().into(),
                    from_id: relationship.from.id,
                    from_type: relationship.from.record_type.as_str().into(),
                    from_title: relationship.from.title,
                    to_id: relationship.to.id,
                    to_type: relationship.to.record_type.as_str().into(),
                    to_title: relationship.to.title,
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
