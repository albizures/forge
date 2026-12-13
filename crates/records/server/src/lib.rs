//! The forge-records daemon: one per directory, serving the typed JSON-RPC contract and the Tool
//! Contract's status query over an owner-only Unix socket. It alone opens the store.
//!
//! [`Daemon`] runs it; the `forge-records` binary connects it to the process.

mod checkout;
mod daemon;
mod workspaces;

pub use daemon::{Daemon, DaemonConfig, restore, run_until_signalled, start_log};
pub use forge_records_app::RegistrationError;
pub use forge_records_store::{MIGRATION_FAILED, REFUSED, Restored, SCHEMA, needs_operator};

use std::{path::Path, sync::Arc};

use forge_records_app::{Application, RecordStatus, RecordType};
use forge_records_rpc::{
    AddRecordCommentRequest, DaemonApiServer, DaemonStatus, DeleteRecordCommentRequest,
    DoneRecordRequest, EditRecordRequest, ListRecordCommentsResponse, ListRecordUpdatesResponse,
    ListRecordsRequest, ListRecordsResponse, OpenGrillingUnderWayfinderRequest, OpenRecordRequest,
    OpenSpecRequest, OpenTaskRequest, OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest,
    OpenWayfinderRequest, ProjectAddRequest, ProjectAddedResponse, ProjectApiServer,
    ProjectEditRequest, ProjectListRequest, ProjectListResponse, ProjectRemoveRequest,
    ProjectRemoved, ProjectResponse, RecordApiServer, RecordIdRequest, RecordResponse,
    RelateRecordRequest, ScopeFilter, WorkspaceRequest,
};
use forge_records_store::SqliteStore;
use jsonrpsee::core::{RpcResult, async_trait};

/// Adapts the typed RPC contract to the application. A request names its Workspace, or a Record
/// whose id is enough; the daemon never selects one and never sees a working directory.
#[derive(Clone)]
pub(crate) struct Service {
    application: Arc<Application>,
    status: Arc<DaemonStatus>,
}

impl Service {
    pub(crate) fn new(application: Application, status: DaemonStatus) -> Self {
        Self {
            application: Arc::new(application),
            status: Arc::new(status),
        }
    }
}

/// The application over the database at `path`, which is opened, and created or migrated if
/// needed, before anything else happens.
pub(crate) fn application(path: &Path) -> Result<Application, RegistrationError> {
    let store = SqliteStore::open(path)?;
    Ok(Application::new(Box::new(store.clone())).with_workspace_repository(Box::new(store)))
}

#[async_trait]
impl DaemonApiServer for Service {
    async fn status(&self) -> RpcResult<DaemonStatus> {
        Ok(DaemonStatus::clone(&self.status))
    }
}

#[async_trait]
impl RecordApiServer for Service {
    async fn check_add(
        &self,
        request: forge_records_rpc::CheckAddRequest,
    ) -> RpcResult<forge_records_rpc::Check> {
        self.application
            .add_check(request.record, &request.check)
            .map_err(rpc_error)
    }
    async fn check_delete(
        &self,
        request: forge_records_rpc::NoteIdRequest,
    ) -> RpcResult<forge_records_rpc::Check> {
        self.application.delete_check(request.id).map_err(rpc_error)
    }
    async fn check_list(
        &self,
        request: forge_records_rpc::CheckListRequest,
    ) -> RpcResult<Vec<forge_records_rpc::Check>> {
        self.application
            .list_checks(request.record)
            .map_err(rpc_error)
    }
    async fn finding_raise(
        &self,
        request: forge_records_rpc::FindingRaiseRequest,
    ) -> RpcResult<forge_records_rpc::Finding> {
        self.application
            .raise_finding(request.record, &request.note)
            .map_err(rpc_error)
    }
    async fn finding_resolve(
        &self,
        request: forge_records_rpc::FindingChangeRequest,
    ) -> RpcResult<forge_records_rpc::Finding> {
        self.application
            .change_finding(
                request.id,
                forge_records_rpc::FindingState::Resolved,
                &request.note,
            )
            .map_err(rpc_error)
    }
    async fn finding_reopen(
        &self,
        request: forge_records_rpc::FindingChangeRequest,
    ) -> RpcResult<forge_records_rpc::Finding> {
        self.application
            .change_finding(
                request.id,
                forge_records_rpc::FindingState::Open,
                &request.note,
            )
            .map_err(rpc_error)
    }
    async fn finding_list(
        &self,
        request: forge_records_rpc::FindingListRequest,
    ) -> RpcResult<Vec<forge_records_rpc::Finding>> {
        self.application
            .list_findings(request.record, request.open)
            .map_err(rpc_error)
    }
    async fn open_initiative(
        &self,
        request: forge_records_rpc::WorkspaceRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        let application =
            self.record_application(&workspace, &mut request.project_scope.project_slugs)?;
        application
            .open_typed_record_with_generators(
                forge_records_app::RecordType::Initiative,
                &request.body,
                request.project_scope.project_slugs,
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn ready(
        &self,
        request: forge_records_rpc::WorkspaceRequest<forge_records_rpc::ReadyRecordsRequest>,
    ) -> RpcResult<forge_records_rpc::ReadyRecordsResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        self.record_application(&workspace, filtered_project(&mut request.scope))?
            .ready_records(
                request.scope,
                request.planning,
                request.include_hitl,
                request.blocked,
            )
            .map(|records| forge_records_rpc::ReadyRecordsResponse {
                records: records
                    .into_iter()
                    .map(|item| forge_records_rpc::ReadyRecordResponse {
                        record: item.record.into(),
                        blocked_by: item.readiness.blocked_by,
                        open_parent_spec: item.readiness.open_parent_spec,
                    })
                    .collect(),
            })
            .map_err(rpc_error)
    }

    async fn open(
        &self,
        request: forge_records_rpc::WorkspaceRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        let application =
            self.record_application(&workspace, &mut request.project_scope.project_slugs)?;
        application
            .open_record_with_generators(
                &request.body,
                request.project_scope.project_slugs,
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_spec(
        &self,
        request: forge_records_rpc::WorkspaceRequest<OpenSpecRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        let application =
            self.record_application(&workspace, std::slice::from_mut(&mut request.project_slug))?;
        application
            .open_typed_record_with_generators(
                forge_records_app::RecordType::Spec,
                &request.body,
                vec![request.project_slug],
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task(
        &self,
        request: forge_records_rpc::WorkspaceRequest<OpenTaskRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        let application =
            self.record_application(&workspace, request.project_slug.as_mut_slice())?;
        application
            .open_typed_record_with_generators(
                forge_records_app::RecordType::Task,
                &request.body,
                request.project_slug.into_iter().collect(),
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_wayfinder(
        &self,
        request: forge_records_rpc::WorkspaceRequest<OpenWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        let application =
            self.record_application(&workspace, &mut request.project_scope.project_slugs)?;
        application
            .open_typed_record_with_generators(
                forge_records_app::RecordType::Wayfinder,
                &request.body,
                request.project_scope.project_slugs,
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task_under_spec(
        &self,
        request: OpenTaskUnderSpecRequest,
    ) -> RpcResult<RecordResponse> {
        self.application
            .open_task_under_spec(&request.body, request.spec_id, request.generated_by_ids)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task_under_wayfinder(
        &self,
        mut request: OpenTaskUnderWayfinderRequest,
    ) -> RpcResult<RecordResponse> {
        self.select_under_parent(request.wayfinder_id, request.project_slug.as_mut_slice())?;
        self.application
            .open_task_under_wayfinder(
                &request.body,
                request.wayfinder_id,
                request.project_slug,
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_grilling_under_wayfinder(
        &self,
        mut request: OpenGrillingUnderWayfinderRequest,
    ) -> RpcResult<RecordResponse> {
        let projects = request
            .project_scope
            .as_mut()
            .map_or(&mut [][..], |scope| scope.project_slugs.as_mut_slice());
        self.select_under_parent(request.wayfinder_id, projects)?;
        self.application
            .open_grilling_under_wayfinder(
                &request.body,
                request.wayfinder_id,
                request.project_scope.map(|scope| scope.project_slugs),
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn show(&self, request: RecordIdRequest) -> RpcResult<RecordResponse> {
        let record = self
            .application
            .show_record(request.id)
            .map_err(rpc_error)?;
        let mut response = RecordResponse::from(record);
        response.forced_completion = self
            .application
            .forced_completion(request.id)
            .map_err(rpc_error)?;
        with_notes(&self.application, response)
    }

    async fn list(
        &self,
        request: forge_records_rpc::WorkspaceRequest<ListRecordsRequest>,
    ) -> RpcResult<ListRecordsResponse> {
        let forge_records_rpc::WorkspaceRequest {
            workspace,
            payload: mut request,
        } = request;
        let application =
            self.record_application(&workspace, filtered_project(&mut request.scope))?;
        let status = request.status.as_deref().map(record_status).transpose()?;
        let record_type = request
            .record_type
            .as_deref()
            .map(record_type)
            .transpose()?;
        let records = application
            .list_records(request.scope, status, record_type)
            .map_err(rpc_error)?;
        let records = records
            .into_iter()
            .map(|record| {
                let mut response = RecordResponse::from(record);
                response.forced_completion = application
                    .forced_completion(response.id)
                    .map_err(rpc_error)?;
                Ok(response)
            })
            .collect::<RpcResult<Vec<_>>>()?;
        Ok(ListRecordsResponse { records })
    }

    async fn edit(&self, request: EditRecordRequest) -> RpcResult<RecordResponse> {
        self.application
            .edit_record(request.id, &request.body)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn start(&self, request: RecordIdRequest) -> RpcResult<RecordResponse> {
        self.application
            .start_record(request.id)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn done(&self, request: DoneRecordRequest) -> RpcResult<RecordResponse> {
        let record = self
            .application
            .done_record(request.id, request.completion_resolution.as_deref())
            .map_err(rpc_error)?;
        with_notes(&self.application, record.into())
    }

    async fn reopen(
        &self,
        request: forge_records_rpc::ReopenRecordRequest,
    ) -> RpcResult<RecordResponse> {
        self.application
            .reopen_record(request.id, &request.message)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn relate(&self, request: RelateRecordRequest) -> RpcResult<RecordResponse> {
        let result = self.application.relate_records(
            request.from_id,
            request.to_id,
            relationship_kind(&request.kind)?,
        );
        result.map(Into::into).map_err(rpc_error)
    }

    async fn unrelate(&self, request: RelateRecordRequest) -> RpcResult<RecordResponse> {
        let kind = relationship_kind(&request.kind)?;
        self.application
            .unrelate_records(request.from_id, request.to_id, kind)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn updates(&self, request: RecordIdRequest) -> RpcResult<ListRecordUpdatesResponse> {
        self.application
            .list_record_updates(request.id)
            .map(|updates| ListRecordUpdatesResponse {
                updates: updates.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }

    async fn comment(
        &self,
        request: AddRecordCommentRequest,
    ) -> RpcResult<forge_records_rpc::RecordCommentResponse> {
        self.application
            .add_record_comment(request.record_id, &request.body, request.author.as_deref())
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn comments(&self, request: RecordIdRequest) -> RpcResult<ListRecordCommentsResponse> {
        self.application
            .list_record_comments(request.id)
            .map(|comments| ListRecordCommentsResponse {
                comments: comments.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }

    async fn comment_delete(&self, request: DeleteRecordCommentRequest) -> RpcResult<()> {
        self.application
            .delete_record_comment(request.record_id, request.comment_id)
            .map_err(rpc_error)
    }
}

impl Service {
    /// The application confined to `workspace`, the one the request names, with each Project of
    /// the request turned into a Project Reference in it. The daemon never selects a Workspace.
    fn record_application(
        &self,
        workspace: &str,
        projects: &mut [String],
    ) -> RpcResult<forge_records_app::Application> {
        let application = self
            .application
            .records_in_workspace(workspace)
            .map_err(rpc_error)?;
        self.select_projects(workspace, projects)?;
        Ok(application)
    }

    /// Turns each Project named for a Record under `parent` into a Project Reference in the
    /// parent's Workspace, which never changes.
    fn select_under_parent(&self, parent: u64, projects: &mut [String]) -> RpcResult<()> {
        let parent = self.application.show_record(parent).map_err(rpc_error)?;
        self.select_projects(&parent.workspace_id, projects)
    }

    fn select_projects(&self, workspace: &str, projects: &mut [String]) -> RpcResult<()> {
        for project in projects {
            *project = self
                .application
                .select_record_project(workspace, project)
                .map_err(rpc_error)?
                .reference();
        }
        Ok(())
    }
}

/// The Project a filter names, if it names one.
fn filtered_project(scope: &mut Option<ScopeFilter>) -> &mut [String] {
    match scope {
        Some(ScopeFilter::Project(project)) => std::slice::from_mut(project),
        Some(ScopeFilter::NoProjects) | None => &mut [],
    }
}

fn record_status(status: &str) -> RpcResult<RecordStatus> {
    match status {
        "open" => Ok(RecordStatus::Open),
        "in_progress" => Ok(RecordStatus::InProgress),
        "done" => Ok(RecordStatus::Done),
        _ => Err(rpc_error(RegistrationError::new(
            "invalid-status",
            "Record status must be open, in_progress, or done",
        ))),
    }
}

fn record_type(record_type: &str) -> RpcResult<RecordType> {
    RecordType::from_name(record_type).ok_or_else(|| {
        rpc_error(RegistrationError::new(
            "invalid-record-type",
            "Record type must be generic, spec, task, wayfinder, grilling, or initiative",
        ))
    })
}

fn relationship_kind(kind: &str) -> RpcResult<forge_records_app::RecordRelationshipKind> {
    match kind {
        "child-of" => Ok(forge_records_app::RecordRelationshipKind::ParentChild),
        "waits-for" => Ok(forge_records_app::RecordRelationshipKind::WaitsFor),
        "builds-on" | "depends-on" | "ordering-only-depends-on" => {
            Err(rpc_error(RegistrationError::new(
                "unsupported-relationship-kind",
                format!("{kind} is no longer a Relationship kind; use waits-for"),
            )))
        }
        "generated-by" => Ok(forge_records_app::RecordRelationshipKind::GeneratedBy),
        "initiative" => Ok(forge_records_app::RecordRelationshipKind::Initiative),
        _ => Err(rpc_error(RegistrationError::new(
            "unsupported-relationship-kind",
            "Relationship kind must be child-of, waits-for, generated-by, or initiative",
        ))),
    }
}

#[async_trait]
impl ProjectApiServer for Service {
    async fn add(
        &self,
        request: WorkspaceRequest<ProjectAddRequest>,
    ) -> RpcResult<ProjectAddedResponse> {
        let WorkspaceRequest { workspace, payload } = request;
        self.application
            .add_project(&workspace, &payload.slug, payload.remote_url.as_deref())
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn list(
        &self,
        request: WorkspaceRequest<ProjectListRequest>,
    ) -> RpcResult<ProjectListResponse> {
        self.application
            .projects(&request.workspace)
            .map(|projects| ProjectListResponse {
                projects: projects.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }

    async fn edit(
        &self,
        request: WorkspaceRequest<ProjectEditRequest>,
    ) -> RpcResult<ProjectResponse> {
        let WorkspaceRequest { workspace, payload } = request;
        self.application
            .edit_project(&workspace, &payload.project, payload.remote_url.as_deref())
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn remove(
        &self,
        request: WorkspaceRequest<ProjectRemoveRequest>,
    ) -> RpcResult<ProjectRemoved> {
        let WorkspaceRequest { workspace, payload } = request;
        self.application
            .remove_project(&workspace, &payload.project)
            .map(|reference| ProjectRemoved {
                reference: reference.qualified(),
                removed: true,
            })
            .map_err(rpc_error)
    }
}

/// Adds the open Finding count and the current verdict per Check name.
fn with_notes(
    application: &forge_records_app::Application,
    mut response: RecordResponse,
) -> RpcResult<RecordResponse> {
    let notes = application.record_notes(response.id).map_err(rpc_error)?;
    response.open_findings = Some(notes.open_findings);
    response.checks = Some(notes.checks);
    Ok(response)
}

fn rpc_error(error: RegistrationError) -> jsonrpsee::types::ErrorObjectOwned {
    jsonrpsee::types::ErrorObjectOwned::owned(-32001, error.message, Some(error.code))
}
