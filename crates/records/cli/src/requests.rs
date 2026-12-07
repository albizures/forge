//! The typed calls the commands make, and how their answers are shown to people.
use crate::{
    client::{Client, answer},
    failure::{Failure, from_call},
    record_selection::{RecordEndpoint, record_client},
};

use forge_records_rpc::{
    AddRecordCommentRequest, DeleteRecordCommentRequest, DoneRecordRequest, EditRecordRequest,
    ListRecordCommentsResponse, ListRecordUpdatesResponse, ListRecordsRequest, ListRecordsResponse,
    OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
    OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
    ProjectApiClient, ProjectHereRequest, ProjectHereResponse, ProjectScopeRequest,
    RecordIdRequest, RecordResponse, RegisterProjectRequest, RegisterProjectResponse,
    RelateRecordRequest,
};

/// Registers with explicit Workspace routing; the cwd is always the client's.
pub(crate) async fn request_register_project_selected(
    client: &Client,
    folder: &str,
    slug: &str,
    workspace: Option<String>,
    cwd: String,
) -> Result<RegisterProjectResponse, Failure> {
    answer(client.register(RegisterProjectRequest {
        folder: folder.into(),
        slug: slug.into(),
        workspace,
        cwd,
    }))
    .await
}

#[must_use]
pub(crate) fn render_project_registered(project: &RegisterProjectResponse) -> String {
    format!(
        "Registered Project `{}` at `{}`. Run `forge-records here` to confirm it.",
        project.reference, project.project_root
    )
}

/// Resolves explicit selectors or the deepest containing Project root.
pub(crate) async fn request_select_project(
    client: &Client,
    folder: &str,
    workspace: Option<String>,
    project: Option<String>,
) -> Result<ProjectHereResponse, Failure> {
    answer(client.here(ProjectHereRequest {
        folder: folder.into(),
        workspace,
        project,
    }))
    .await
}
#[must_use]
pub(crate) fn render_project_here(project: &ProjectHereResponse) -> String {
    format!(
        "Project `{}` is registered at `{}` (origin: `{}`).",
        project.reference, project.project_root, project.origin_url
    )
}
/// Opens a generic Record through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_record(
    endpoint: &RecordEndpoint,
    body: &str,
    project_slugs: Vec<String>,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open(OpenRecordRequest {
            body: body.into(),
            project_scope: ProjectScopeRequest { project_slugs },
            generated_by_ids,
        })
        .await
        .map_err(from_call)
}
#[must_use]
pub(crate) fn render_record_opened(record: &RecordResponse) -> String {
    format!(
        "Opened {} {} ({})",
        record.record_type, record.id, record.status
    )
}

/// Opens a Workspace-owned Initiative through the daemon.
/// # Errors
/// Returns selection, endpoint or validation errors.
pub(crate) async fn request_open_initiative(
    endpoint: &RecordEndpoint,
    body: &str,
    project_slugs: Vec<String>,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_initiative(OpenRecordRequest {
            body: body.into(),
            project_scope: ProjectScopeRequest { project_slugs },
            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Lists workflow readiness without requiring provider configuration.
/// # Errors
/// Returns selection, endpoint or validation errors.
pub(crate) async fn request_ready_records(
    endpoint: &RecordEndpoint,
    planning: bool,
    include_hitl: bool,
    blocked: bool,
) -> Result<forge_records_rpc::ReadyRecordsResponse, Failure> {
    record_client(endpoint)
        .ready(forge_records_rpc::ReadyRecordsRequest {
            planning,
            include_hitl,
            blocked,
        })
        .await
        .map_err(from_call)
}

/// Opens a Spec through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_spec(
    endpoint: &RecordEndpoint,
    body: &str,
    project_slug: String,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_spec(OpenSpecRequest {
            body: body.into(),
            project_slug,
            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Opens a Wayfinder through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_wayfinder(
    endpoint: &RecordEndpoint,
    body: &str,
    project_slugs: Vec<String>,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_wayfinder(OpenWayfinderRequest {
            body: body.into(),
            project_scope: ProjectScopeRequest { project_slugs },
            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Opens a standalone Task through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_task(
    endpoint: &RecordEndpoint,
    body: &str,
    project_slug: Option<String>,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_task(OpenTaskRequest {
            body: body.into(),
            project_slug,

            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Opens a Task under a Spec through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_task_under_spec(
    endpoint: &RecordEndpoint,
    body: &str,
    spec_id: u64,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_task_under_spec(OpenTaskUnderSpecRequest {
            body: body.into(),
            spec_id,
            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Opens a Task under a Wayfinder through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_task_under_wayfinder(
    endpoint: &RecordEndpoint,
    body: &str,
    wayfinder_id: u64,
    project_slug: Option<String>,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_task_under_wayfinder(OpenTaskUnderWayfinderRequest {
            body: body.into(),
            wayfinder_id,
            project_slug,

            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Opens a Grilling under a Wayfinder through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_open_grilling_under_wayfinder(
    endpoint: &RecordEndpoint,
    body: &str,
    wayfinder_id: u64,
    project_slugs: Option<Vec<String>>,
    generated_by_ids: Vec<u64>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .open_grilling_under_wayfinder(OpenGrillingUnderWayfinderRequest {
            body: body.into(),
            wayfinder_id,
            project_scope: project_slugs.map(|project_slugs| ProjectScopeRequest { project_slugs }),
            generated_by_ids,
        })
        .await
        .map_err(from_call)
}

/// Lists Records through the daemon using optional scope, status, and type filters.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_list_records(
    endpoint: &RecordEndpoint,
    project_slug: Option<String>,
    status: Option<String>,
    record_type: Option<String>,
) -> Result<ListRecordsResponse, Failure> {
    record_client(endpoint)
        .list(ListRecordsRequest {
            project_slug,
            status,
            record_type,
        })
        .await
        .map_err(from_call)
}

/// Adds a Check to any Record.
///
/// # Errors
/// Returns endpoint, Workspace selection or validation errors.
pub(crate) async fn request_check_add(
    endpoint: &RecordEndpoint,
    record: u64,
    check: forge_records_rpc::NewCheck,
) -> Result<forge_records_rpc::Check, Failure> {
    record_client(endpoint)
        .check_add(forge_records_rpc::CheckAddRequest { record, check })
        .await
        .map_err(from_call)
}
/// Deletes a Check added by mistake.
///
/// # Errors
/// Returns endpoint, missing or migrated Check errors.
pub(crate) async fn request_check_delete(
    endpoint: &RecordEndpoint,
    id: u64,
) -> Result<forge_records_rpc::Check, Failure> {
    record_client(endpoint)
        .check_delete(forge_records_rpc::NoteIdRequest { id })
        .await
        .map_err(from_call)
}
/// Lists a Record's Checks, newest first.
///
/// # Errors
/// Returns endpoint or Workspace selection errors.
pub(crate) async fn request_check_list(
    endpoint: &RecordEndpoint,
    record: u64,
) -> Result<Vec<forge_records_rpc::Check>, Failure> {
    record_client(endpoint)
        .check_list(forge_records_rpc::CheckListRequest { record })
        .await
        .map_err(from_call)
}
/// Raises a Finding on any Record.
///
/// # Errors
/// Returns endpoint, Workspace selection or validation errors.
pub(crate) async fn request_finding_raise(
    endpoint: &RecordEndpoint,
    record: u64,
    note: forge_records_rpc::FindingNote,
) -> Result<forge_records_rpc::Finding, Failure> {
    record_client(endpoint)
        .finding_raise(forge_records_rpc::FindingRaiseRequest { record, note })
        .await
        .map_err(from_call)
}
/// Moves a Finding to `to`: resolves an Open one or reopens a Resolved one.
///
/// # Errors
/// Returns endpoint, validation or state errors.
pub(crate) async fn request_finding_change(
    endpoint: &RecordEndpoint,
    id: u64,
    to: forge_records_rpc::FindingState,
    note: forge_records_rpc::FindingNote,
) -> Result<forge_records_rpc::Finding, Failure> {
    let client = record_client(endpoint);
    let request = forge_records_rpc::FindingChangeRequest { id, note };
    match to {
        forge_records_rpc::FindingState::Resolved => {
            client.finding_resolve(request).await.map_err(from_call)
        }
        forge_records_rpc::FindingState::Open => {
            client.finding_reopen(request).await.map_err(from_call)
        }
    }
}
/// Lists a Record's Findings with their activities, newest first.
///
/// # Errors
/// Returns endpoint or Workspace selection errors.
pub(crate) async fn request_finding_list(
    endpoint: &RecordEndpoint,
    record: u64,
    open: bool,
) -> Result<Vec<forge_records_rpc::Finding>, Failure> {
    record_client(endpoint)
        .finding_list(forge_records_rpc::FindingListRequest { record, open })
        .await
        .map_err(from_call)
}

/// Requests a Record lifecycle operation through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_show_record(
    endpoint: &RecordEndpoint,
    id: u64,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .show(RecordIdRequest { id })
        .await
        .map_err(from_call)
}
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_edit_record(
    endpoint: &RecordEndpoint,
    id: u64,
    body: &str,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .edit(EditRecordRequest {
            id,
            body: body.into(),
        })
        .await
        .map_err(from_call)
}
/// # Errors
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_start_record(
    endpoint: &RecordEndpoint,
    id: u64,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .start(RecordIdRequest { id })
        .await
        .map_err(from_call)
}
/// Completes an Open or In Progress Record; from Open the resolution is required.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_done_record(
    endpoint: &RecordEndpoint,
    id: u64,
    completion_resolution: Option<String>,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .done(DoneRecordRequest {
            id,
            completion_resolution,
        })
        .await
        .map_err(from_call)
}
/// Returns an In Progress or Done Record to Open with an explanation.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_reopen_record(
    endpoint: &RecordEndpoint,
    id: u64,
    message: String,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .reopen(forge_records_rpc::ReopenRecordRequest { id, message })
        .await
        .map_err(from_call)
}
/// Links a directional Record Relationship through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_relate_record(
    endpoint: &RecordEndpoint,
    from_id: u64,
    to_id: u64,
    kind: String,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .relate(RelateRecordRequest {
            from_id,
            to_id,
            kind,
        })
        .await
        .map_err(from_call)
}
/// Removes a directional Record Relationship through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_unrelate_record(
    endpoint: &RecordEndpoint,
    from_id: u64,
    to_id: u64,
    kind: String,
) -> Result<RecordResponse, Failure> {
    record_client(endpoint)
        .unrelate(RelateRecordRequest {
            from_id,
            to_id,
            kind,
        })
        .await
        .map_err(from_call)
}
/// Requests a Record's Forge-authored Update Log through the daemon.
///
/// # Errors
///
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_add_record_comment(
    endpoint: &RecordEndpoint,
    record_id: u64,
    body: &str,
    author: Option<String>,
) -> Result<forge_records_rpc::RecordCommentResponse, Failure> {
    record_client(endpoint)
        .comment(AddRecordCommentRequest {
            record_id,
            body: body.into(),
            author,
        })
        .await
        .map_err(from_call)
}
/// # Errors
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_record_comments(
    endpoint: &RecordEndpoint,
    id: u64,
) -> Result<ListRecordCommentsResponse, Failure> {
    record_client(endpoint)
        .comments(RecordIdRequest { id })
        .await
        .map_err(from_call)
}
/// # Errors
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_delete_record_comment(
    endpoint: &RecordEndpoint,
    record_id: u64,
    comment_id: u64,
) -> Result<(), Failure> {
    record_client(endpoint)
        .comment_delete(DeleteRecordCommentRequest {
            record_id,
            comment_id,
        })
        .await
        .map_err(from_call)
}
/// # Errors
/// Returns an endpoint or daemon validation error.
pub(crate) async fn request_record_updates(
    endpoint: &RecordEndpoint,
    id: u64,
) -> Result<ListRecordUpdatesResponse, Failure> {
    record_client(endpoint)
        .updates(RecordIdRequest { id })
        .await
        .map_err(from_call)
}
fn render_completion(record: &RecordResponse, text: &mut String) {
    use std::fmt::Write as _;
    if let Some(evidence) = &record.forced_completion {
        let _ = write!(
            text,
            "\nForced completion by {} (update {}): {}",
            evidence.actor, evidence.update_id, evidence.resolution
        );
        for gate in &evidence.bypassed_gates {
            let _ = write!(text, "\nBypassed {}: {}", gate.code, gate.message);
        }
    }
}

fn verdict_name(verdict: Option<forge_records_rpc::Verdict>) -> &'static str {
    match verdict {
        Some(forge_records_rpc::Verdict::Pass) => "pass",
        Some(forge_records_rpc::Verdict::Fail) => "fail",
        None => "no current verdict",
    }
}

/// The one line `done` prints when the Record has open Findings or failing current
/// Checks; `None` when it has neither.
#[must_use]
pub(crate) fn completion_notice(record: &RecordResponse) -> Option<String> {
    let open = record.open_findings.unwrap_or(0);
    let failing = record
        .checks
        .iter()
        .flatten()
        .filter(|check| check.verdict == Some(forge_records_rpc::Verdict::Fail))
        .count();
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let open = usize::try_from(open).unwrap_or(usize::MAX);
    match (open, failing) {
        (0, 0) => None,
        (open, 0) => Some(format!("Done with {}.", plural(open, "open Finding"))),
        (0, failing) => Some(format!("Done with {}.", plural(failing, "failing Check"))),
        (open, failing) => Some(format!(
            "Done with {} and {}.",
            plural(open, "open Finding"),
            plural(failing, "failing Check")
        )),
    }
}

/// One line per Check: ID, name, verdict, author and text, then any labels.
#[must_use]
pub(crate) fn render_checks(checks: &[forge_records_rpc::Check]) -> String {
    checks
        .iter()
        .map(|check| {
            let verdict = match check.verdict {
                forge_records_rpc::Verdict::Pass => "pass",
                forge_records_rpc::Verdict::Fail => "fail",
            };
            format!(
                "Check {} {} [{verdict}{}]{}: {}{}",
                check.id,
                check.name,
                if check.invalidated {
                    ", invalidated"
                } else {
                    ""
                },
                check
                    .author
                    .as_deref()
                    .map_or(String::new(), |author| format!(" by {author}")),
                check.message,
                render_labels(&check.labels),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Each Finding with its state and text, then its activities newest first.
#[must_use]
pub(crate) fn render_findings(findings: &[forge_records_rpc::Finding]) -> String {
    use std::fmt::Write as _;
    findings
        .iter()
        .map(|finding| {
            let state = match finding.state {
                forge_records_rpc::FindingState::Open => "open",
                forge_records_rpc::FindingState::Resolved => "resolved",
            };
            let mut text = format!(
                "Finding {} [{state}]: {}{}",
                finding.id,
                finding.message,
                render_labels(&finding.labels)
            );
            for activity in &finding.activities {
                let action = match activity.action {
                    forge_records_rpc::FindingAction::Raise => "raise",
                    forge_records_rpc::FindingAction::Resolve => "resolve",
                    forge_records_rpc::FindingAction::Reopen => "reopen",
                    forge_records_rpc::FindingAction::Note => "note",
                };
                let _ = write!(
                    text,
                    "\n  {action}{}: {}{}",
                    activity
                        .author
                        .as_deref()
                        .map_or(String::new(), |author| format!(" by {author}")),
                    activity.message,
                    render_labels(&activity.labels)
                );
            }
            text
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn render_labels(labels: &[forge_records_rpc::Label]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    format!(
        " ({})",
        labels
            .iter()
            .map(|label| format!("{}={}", label.name, label.value))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

#[must_use]
pub(crate) fn render_record(record: &RecordResponse) -> String {
    use std::fmt::Write as _;
    let mut text = format!(
        "{} {} ({})\n\n{}",
        record.record_type, record.id, record.status, record.body
    );
    render_completion(record, &mut text);
    for relationship in &record.relationships {
        let _ = write!(
            text,
            "\nRelationship {} {} -> {}",
            relationship.kind, relationship.from_id, relationship.to_id,
        );
    }
    if let Some(open) = record.open_findings {
        let _ = write!(text, "\nOpen Findings: {open}");
    }
    for check in record.checks.iter().flatten() {
        let _ = write!(
            text,
            "\nCheck {}: {}",
            check.name,
            verdict_name(check.verdict)
        );
    }
    text
}
#[must_use]
pub(crate) fn render_record_list(records: &ListRecordsResponse) -> String {
    records
        .records
        .iter()
        .map(render_record)
        .collect::<Vec<_>>()
        .join("\n\n")
}
#[must_use]
pub(crate) fn render_record_comments(comments: &ListRecordCommentsResponse) -> String {
    comments
        .comments
        .iter()
        .map(|comment| {
            format!(
                "Comment {} {}{}\n{}",
                comment.id,
                comment.created_at_millis,
                comment
                    .author
                    .as_deref()
                    .map_or(String::new(), |author| format!(" {author}")),
                comment.body
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
#[must_use]
pub(crate) fn render_record_updates(updates: &ListRecordUpdatesResponse) -> String {
    updates
        .updates
        .iter()
        .map(|update| {
            let detail = if let Some(id) = update.check_id {
                format!(" Check {id}")
            } else if let Some(id) = update.finding_id {
                format!(" Finding {id}")
            } else if let Some(id) = update.finding_activity_id {
                format!(" Finding Activity {id}")
            } else if let Some(id) = update.assessment_id {
                format!(" Assessment {id}")
            } else if let (Some(from), Some(to)) = (&update.from_mode, &update.to_mode) {
                format!(
                    " {from} -> {to} by {}: {}",
                    update.mode_actor.as_deref().unwrap_or(""),
                    update.mode_message.as_deref().unwrap_or("")
                )
            } else if let Some(message) = &update.message {
                format!(
                    " {} -> open: {message}{}",
                    update.from_status.as_deref().unwrap_or(""),
                    update
                        .previous_resolution
                        .as_deref()
                        .map_or(String::new(), |r| format!(" (was resolved: {r})"))
                )
            } else {
                match (
                    &update.from_status,
                    &update.to_status,
                    update.related_record_id.or(update.comment_id),
                ) {
                    (Some(from), Some(to), _) => format!(" {from} -> {to}"),
                    (_, _, Some(id)) => format!(
                        " Record {id}{}",
                        update
                            .relationship_kind
                            .as_deref()
                            .map_or(String::new(), |kind| format!(" ({kind})"))
                    ),
                    _ => String::new(),
                }
            };
            format!(
                "Update {} {} {}{}",
                update.id, update.created_at_millis, update.kind, detail
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
#[cfg(test)]
mod tests {
    use super::*;
    use forge_records_rpc::{ListRecordUpdatesResponse, RecordResponse, RecordUpdateResponse};

    #[test]
    fn record_list_renders_records_in_response_order() {
        let records = ListRecordsResponse {
            records: vec![RecordResponse {
                forced_completion: None,
                checks: None,
                open_findings: None,
                workspace_id: "test".into(),
                id: 4,
                record_type: "generic".into(),
                body: "body".into(),
                project_scope: ProjectScopeRequest {
                    project_slugs: vec![],
                },
                status: "open".into(),
                completion_resolution: None,
                relationships: vec![],
            }],
        };
        assert_eq!(render_record_list(&records), "generic 4 (open)\n\nbody");
    }

    #[test]
    fn update_log_rendering_keeps_response_order_and_omits_content() {
        assert_eq!(
            render_record_updates(&ListRecordUpdatesResponse {
                updates: vec![RecordUpdateResponse {
                    from_mode: None,
                    to_mode: None,
                    mode_actor: None,
                    mode_message: None,
                    message: None,
                    previous_resolution: None,
                    assessment_id: None,
                    finding_activity_id: None,
                    check_id: None,
                    finding_id: None,
                    id: 7,
                    created_at_millis: 42,
                    kind: "status-transition".into(),
                    from_status: Some("open".into()),
                    to_status: Some("in_progress".into()),
                    related_record_id: None,
                    relationship_kind: None,
                    comment_id: None,
                }],
            }),
            "Update 7 42 status-transition open -> in_progress"
        );
    }

    #[test]
    fn record_output_identifies_the_new_record() {
        assert_eq!(
            render_record_opened(&RecordResponse {
                forced_completion: None,
                checks: None,
                open_findings: None,
                workspace_id: "test".into(),
                id: 4,
                record_type: "generic".into(),
                body: "body".into(),
                project_scope: ProjectScopeRequest {
                    project_slugs: vec![]
                },
                status: "open".into(),
                completion_resolution: None,
                relationships: vec![],
            }),
            "Opened generic 4 (open)"
        );
    }
}
