//! The forge-records daemon: one per directory, serving the typed JSON-RPC contract and the Tool
//! Contract's status query over an owner-only Unix socket. It alone opens the store.
//!
//! [`Daemon`] runs it; the `forge-records` binary connects it to the process.

mod daemon;
mod workspaces;

pub use daemon::{Daemon, DaemonConfig, restore, run_until_signalled, start_log};
pub use forge_records_app::RegistrationError;
pub use forge_records_store::{MIGRATION_FAILED, REFUSED, Restored, SCHEMA, needs_operator};

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use forge_records_app::{Application, Project, RecordStatus, RecordType, RepositoryInspector};
use forge_records_rpc::{
    AddRecordCommentRequest, DaemonApiServer, DaemonStatus, DeleteRecordCommentRequest,
    DoneRecordRequest, EditRecordRequest, ListRecordCommentsResponse, ListRecordUpdatesResponse,
    ListRecordsRequest, ListRecordsResponse, OpenGrillingUnderWayfinderRequest, OpenRecordRequest,
    OpenSpecRequest, OpenTaskRequest, OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest,
    OpenWayfinderRequest, ProjectApiServer, ProjectHereRequest, ProjectHereResponse,
    RecordApiServer, RecordIdRequest, RecordResponse, RegisterProjectRequest,
    RegisterProjectResponse, RelateRecordRequest,
};
use forge_records_store::SqliteProjectRepository;
use jsonrpsee::core::{RpcResult, async_trait};

/// Adapts the typed RPC contract to the application. Requests carry their own selection; the
/// daemon never uses its own working directory.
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

/// Git command implementation kept at the daemon composition edge.
pub struct GitInspector;

impl RepositoryInspector for GitInspector {
    fn inspect(&self, folder: &Path) -> Result<Project, RegistrationError> {
        let canonical = fs::canonicalize(folder).map_err(|_| {
            RegistrationError::new(
                "invalid-folder",
                format!("`{}` is not an existing folder", folder.display()),
            )
        })?;
        if !canonical.is_dir() {
            return Err(RegistrationError::new(
                "invalid-folder",
                format!("`{}` is not a folder", canonical.display()),
            ));
        }
        let root = git(&canonical, &["rev-parse", "--show-toplevel"]).map_err(|()| {
            RegistrationError::new(
                "not-git",
                format!(
                    "`{}` is not an eligible Git repository",
                    canonical.display()
                ),
            )
        })?;
        let root = fs::canonicalize(root).map_err(|_| {
            RegistrationError::new("not-git", "could not resolve Git worktree root")
        })?;
        if root != canonical {
            return Err(RegistrationError::new(
                "not-main-worktree",
                "the Project folder must be the Git main worktree root",
            ));
        }
        let git_dir = resolve_git_path(
            &root,
            &git(&root, &["rev-parse", "--git-dir"]).map_err(|()| {
                RegistrationError::new("not-git", "could not inspect Git directory")
            })?,
        );
        let common_dir = resolve_git_path(
            &root,
            &git(&root, &["rev-parse", "--git-common-dir"]).map_err(|()| {
                RegistrationError::new("not-git", "could not inspect Git common directory")
            })?,
        );
        if git_dir != common_dir {
            return Err(RegistrationError::new(
                "not-main-worktree",
                "only a Git main worktree may be registered as a Project",
            ));
        }
        let origin_url = git(&root, &["remote", "get-url", "origin"]).map_err(|()| {
            RegistrationError::new(
                "missing-origin",
                "Git remote `origin` is required to register a Project",
            )
        })?;
        Ok(Project {
            reference: String::new(),
            workspace_id: String::new(),
            slug: String::new(),
            project_root: root,
            origin_url,
        })
    }
}

fn git(folder: &Path, arguments: &[&str]) -> Result<String, ()> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(arguments)
        .output()
        .map_err(|_| ())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(())
    }
}

fn resolve_git_path(root: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    fs::canonicalize(if path.is_absolute() {
        path.to_owned()
    } else {
        root.join(path)
    })
    .unwrap_or_else(|_| root.join(path))
}

/// The application over the database at `path`, which is opened, and created or migrated if
/// needed, before anything else happens.
pub(crate) fn application(path: &Path) -> Result<Application, RegistrationError> {
    let open = || SqliteProjectRepository::open(path);
    Ok(Application::new(Box::new(open()?), Box::new(GitInspector))
        .with_workspace_repository(Box::new(open()?)))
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
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::CheckAddRequest>,
    ) -> RpcResult<forge_records_rpc::Check> {
        self.record_application(&request.selection, &mut [])?
            .add_check(request.record.record, &request.record.check)
            .map_err(rpc_error)
    }
    async fn check_delete(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::NoteIdRequest>,
    ) -> RpcResult<forge_records_rpc::Check> {
        self.record_application(&request.selection, &mut [])?
            .delete_check(request.record.id)
            .map_err(rpc_error)
    }
    async fn check_list(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::CheckListRequest>,
    ) -> RpcResult<Vec<forge_records_rpc::Check>> {
        self.record_application(&request.selection, &mut [])?
            .list_checks(request.record.record)
            .map_err(rpc_error)
    }
    async fn finding_raise(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::FindingRaiseRequest>,
    ) -> RpcResult<forge_records_rpc::Finding> {
        self.record_application(&request.selection, &mut [])?
            .raise_finding(request.record.record, &request.record.note)
            .map_err(rpc_error)
    }
    async fn finding_resolve(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::FindingChangeRequest>,
    ) -> RpcResult<forge_records_rpc::Finding> {
        self.record_application(&request.selection, &mut [])?
            .change_finding(
                request.record.id,
                forge_records_rpc::FindingState::Resolved,
                &request.record.note,
            )
            .map_err(rpc_error)
    }
    async fn finding_reopen(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::FindingChangeRequest>,
    ) -> RpcResult<forge_records_rpc::Finding> {
        self.record_application(&request.selection, &mut [])?
            .change_finding(
                request.record.id,
                forge_records_rpc::FindingState::Open,
                &request.record.note,
            )
            .map_err(rpc_error)
    }
    async fn finding_list(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::FindingListRequest>,
    ) -> RpcResult<Vec<forge_records_rpc::Finding>> {
        self.record_application(&request.selection, &mut [])?
            .list_findings(request.record.record, request.record.open)
            .map_err(rpc_error)
    }
    async fn open_initiative(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, &mut request.project_scope.project_slugs)?;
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
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::ReadyRecordsRequest>,
    ) -> RpcResult<forge_records_rpc::ReadyRecordsResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .ready_records(request.planning, request.include_hitl, request.blocked)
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
        request: forge_records_rpc::SelectedRecordRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, &mut request.project_scope.project_slugs)?;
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
        request: forge_records_rpc::SelectedRecordRequest<OpenSpecRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, std::slice::from_mut(&mut request.project_slug))?;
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
        request: forge_records_rpc::SelectedRecordRequest<OpenTaskRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, request.project_slug.as_mut_slice())?;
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
        request: forge_records_rpc::SelectedRecordRequest<OpenWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, &mut request.project_scope.project_slugs)?;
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
        request: forge_records_rpc::SelectedRecordRequest<OpenTaskUnderSpecRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        application
            .open_task_under_spec(&request.body, request.spec_id, request.generated_by_ids)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task_under_wayfinder(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<OpenTaskUnderWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, request.project_slug.as_mut_slice())?;
        application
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
        request: forge_records_rpc::SelectedRecordRequest<OpenGrillingUnderWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let projects = request
            .project_scope
            .as_mut()
            .map_or(&mut [][..], |scope| scope.project_slugs.as_mut_slice());
        let application = self.record_application(&selection, projects)?;
        application
            .open_grilling_under_wayfinder(
                &request.body,
                request.wayfinder_id,
                request.project_scope.map(|scope| scope.project_slugs),
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn show(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        let record = application.show_record(request.id).map_err(rpc_error)?;
        let mut response = RecordResponse::from(record);
        response.forced_completion = application
            .forced_completion(request.id)
            .map_err(rpc_error)?;
        with_notes(&application, response)
    }

    async fn list(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<ListRecordsRequest>,
    ) -> RpcResult<ListRecordsResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, request.project_slug.as_mut_slice())?;
        let status = request.status.as_deref().map(record_status).transpose()?;
        let record_type = request
            .record_type
            .as_deref()
            .map(record_type)
            .transpose()?;
        let records = application
            .list_records(request.project_slug, status, record_type)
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

    async fn edit(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<EditRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .edit_record(request.id, &request.body)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn start(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .start_record(request.id)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn done(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<DoneRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        let record = application
            .done_record(request.id, request.completion_resolution.as_deref())
            .map_err(rpc_error)?;
        with_notes(&application, record.into())
    }

    async fn reopen(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<forge_records_rpc::ReopenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .reopen_record(request.id, &request.message)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn relate(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RelateRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        let result = application.relate_records(
            request.from_id,
            request.to_id,
            relationship_kind(&request.kind)?,
        );
        result.map(Into::into).map_err(rpc_error)
    }

    async fn unrelate(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RelateRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let kind = relationship_kind(&request.kind)?;
        self.record_application(&selection, &mut [])?
            .unrelate_records(request.from_id, request.to_id, kind)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn updates(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ListRecordUpdatesResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .list_record_updates(request.id)
            .map(|updates| ListRecordUpdatesResponse {
                updates: updates.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }

    async fn comment(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<AddRecordCommentRequest>,
    ) -> RpcResult<forge_records_rpc::RecordCommentResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .add_record_comment(request.record_id, &request.body, request.author.as_deref())
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn comments(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ListRecordCommentsResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .list_record_comments(request.id)
            .map(|comments| ListRecordCommentsResponse {
                comments: comments.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }

    async fn comment_delete(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<DeleteRecordCommentRequest>,
    ) -> RpcResult<()> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .delete_record_comment(request.record_id, request.comment_id)
            .map_err(rpc_error)
    }
}

impl Service {
    fn record_application(
        &self,
        selection: &forge_records_rpc::RecordSelection,
        projects: &mut [String],
    ) -> RpcResult<forge_records_app::Application> {
        let workspace = self.record_workspace(selection, projects)?;
        self.application
            .records_in_workspace(&workspace)
            .map_err(rpc_error)
    }

    fn record_workspace(
        &self,
        selection: &forge_records_rpc::RecordSelection,
        projects: &mut [String],
    ) -> RpcResult<String> {
        let cwd = selection.cwd.as_deref().map(std::path::Path::new);
        if cwd.is_some_and(|cwd| !cwd.is_absolute()) {
            return Err(rpc_error(RegistrationError::new(
                "invalid-folder",
                "client cwd must be absolute",
            )));
        }
        let mut project_workspace = None;
        for project in projects.iter().filter(|project| project.contains('/')) {
            let reference =
                forge_records_app::ProjectReference::parse(project).map_err(rpc_error)?;
            if project_workspace
                .as_ref()
                .is_some_and(|owner| owner != &reference.workspace_id)
            {
                return Err(rpc_error(RegistrationError::new(
                    "cross-workspace-record",
                    "Record Projects must share one Workspace",
                )));
            }
            project_workspace = Some(reference.workspace_id);
        }
        if selection.workspace.is_none() && project_workspace.is_none() && cwd.is_none() {
            return Err(rpc_error(RegistrationError::new(
                "workspace-selection-required",
                "supply a Workspace or an absolute client cwd",
            )));
        }
        let cwd = cwd.unwrap_or_else(|| std::path::Path::new("/"));
        let workspace = self
            .application
            .select_workspace(
                selection.workspace.as_deref(),
                project_workspace.as_deref(),
                cwd,
            )
            .map_err(rpc_error)?;
        for project in projects {
            *project = self
                .application
                .select_project(Some(&workspace.id), Some(project), cwd)
                .map_err(rpc_error)?
                .reference;
        }
        Ok(workspace.id)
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
    match record_type {
        "generic" => Ok(RecordType::Generic),
        "spec" => Ok(RecordType::Spec),
        "task" => Ok(RecordType::Task),
        "wayfinder" => Ok(RecordType::Wayfinder),
        "grilling" => Ok(RecordType::Grilling),
        "initiative" => Ok(RecordType::Initiative),
        _ => Err(rpc_error(RegistrationError::new(
            "invalid-record-type",
            "Record type must be generic, spec, task, wayfinder, grilling, or initiative",
        ))),
    }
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
    async fn register(
        &self,
        request: RegisterProjectRequest,
    ) -> RpcResult<RegisterProjectResponse> {
        if !Path::new(&request.folder).is_absolute() || !Path::new(&request.cwd).is_absolute() {
            return Err(rpc_error(RegistrationError::new(
                "invalid-project-root",
                "Project root and client cwd must be absolute paths",
            )));
        }
        self.application
            .register_selected_project(
                request.workspace.as_deref(),
                Path::new(&request.folder),
                &request.slug,
                Path::new(&request.cwd),
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn here(&self, request: ProjectHereRequest) -> RpcResult<ProjectHereResponse> {
        if !Path::new(&request.folder).is_absolute() {
            return Err(rpc_error(RegistrationError::new(
                "invalid-folder",
                "client cwd must be an absolute path",
            )));
        }
        self.application
            .select_project(
                request.workspace.as_deref(),
                request.project.as_deref(),
                Path::new(&request.folder),
            )
            .map(Into::into)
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
