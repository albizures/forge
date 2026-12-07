//! Daemon composition root and HTTP adapters.
//!
//! The daemon listens on loopback by default. Binding it to a remote address
//! exposes an unauthenticated service, so use that only on a trusted private network.

mod browser;
mod workspaces;
mod worktrees;
pub use worktrees::GitWorktreeAdapter;

use std::{
    env, fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Command,
    str::FromStr,
    sync::Arc,
};

use tokio::io::AsyncReadExt;

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{StatusCode, header},
    routing::{get, post},
};
use forge_records_app::{
    Application, Project, RecordStatus, RecordType, RegistrationError, RepositoryInspector,
};
use forge_records_rpc::{
    AddRecordCommentRequest, CreateManagedWorktreeRequest, DeleteRecordCommentRequest,
    DoneRecordRequest, EditRecordRequest, ListManagedWorktreesRequest,
    ListManagedWorktreesResponse, ListRecordCommentsResponse, ListRecordUpdatesResponse,
    ListRecordsRequest, ListRecordsResponse, ManagedWorktreeResponse, ManagementStatus,
    OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
    OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
    ProjectApiServer, ProjectHereRequest, ProjectHereResponse, RecordApiServer, RecordIdRequest,
    RecordResponse, RegisterProjectRequest, RegisterProjectResponse, RelateRecordRequest,
    RemoveManagedWorktreeRequest, RevisionIdentity, SetProjectSetupHookRequest, SystemApiServer,
    SystemStatusResponse, WorktreeApiServer,
};
use forge_records_store::SqliteProjectRepository;
use fs2::FileExt;
use jsonrpsee::{
    core::{RpcResult, async_trait},
    server::{Server, stop_channel},
};
use tower::ServiceExt;
use tracing::{info, warn};

/// Loopback address used when neither supported configuration source is set.
pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:45003";

/// Explicit inputs supplied by Forgeup when it launches a Managed Daemon.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedLaunchInputs {
    pub bind_addr: String,
    pub store_path: String,
    pub runtime_record_path: String,
    pub lifecycle_control_endpoint: String,
    pub lifecycle_credential: String,
    pub daemon_instance_id: String,
}

/// Managed-only configuration retained at the server composition boundary.
#[derive(Clone, Eq, PartialEq)]
pub struct ManagedDaemonConfig {
    pub runtime_record_path: PathBuf,
    pub lifecycle_control_endpoint: PathBuf,
    lifecycle_credential: String,
    pub daemon_instance_id: String,
}

impl std::fmt::Debug for ManagedDaemonConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ManagedDaemonConfig")
            .field("runtime_record_path", &self.runtime_record_path)
            .field(
                "lifecycle_control_endpoint",
                &self.lifecycle_control_endpoint,
            )
            .field("lifecycle_credential", &"[redacted]")
            .field("daemon_instance_id", &self.daemon_instance_id)
            .finish()
    }
}

impl ManagedDaemonConfig {
    /// Credential used only by the per-instance lifecycle listener.
    #[must_use]
    pub fn lifecycle_credential(&self) -> &str {
        &self.lifecycle_credential
    }
}

/// Daemon startup configuration resolved before the listener is opened.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DaemonConfig {
    /// Address owned by the one daemon listener.
    pub bind_addr: SocketAddr,
    /// Database path selected for this daemon instance.
    pub store_path: PathBuf,
    /// Present only when Forgeup explicitly owns this daemon launch.
    pub managed: Option<ManagedDaemonConfig>,
}

impl DaemonConfig {
    /// Resolves manual-launch configuration with an explicit flag taking precedence over the environment.
    ///
    /// # Errors
    ///
    /// Returns an error when the selected address is not a socket address.
    pub fn resolve(
        flag_bind_addr: Option<&str>,
        env_bind_addr: Option<&str>,
    ) -> Result<Self, String> {
        let value = flag_bind_addr
            .or(env_bind_addr)
            .unwrap_or(DEFAULT_BIND_ADDR);
        let bind_addr = SocketAddr::from_str(value)
            .map_err(|error| format!("invalid daemon bind address `{value}`: {error}"))?;
        Ok(Self {
            bind_addr,
            store_path: env::var_os("FORGE_STORE_PATH")
                .map_or_else(|| PathBuf::from("forge.sqlite3"), PathBuf::from),
            managed: None,
        })
    }

    /// Resolves the explicit Managed Daemon configuration without consulting ambient settings.
    ///
    /// # Errors
    ///
    /// Returns an error when any managed input is empty or its bind address is malformed.
    pub fn managed(inputs: ManagedLaunchInputs) -> Result<Self, String> {
        let bind_addr = SocketAddr::from_str(&inputs.bind_addr).map_err(|error| {
            format!(
                "invalid managed daemon bind address `{}`: {error}",
                inputs.bind_addr
            )
        })?;
        let required = [
            ("store path", &inputs.store_path),
            ("runtime-record path", &inputs.runtime_record_path),
            (
                "lifecycle-control endpoint",
                &inputs.lifecycle_control_endpoint,
            ),
            ("lifecycle credential", &inputs.lifecycle_credential),
            ("daemon-instance ID", &inputs.daemon_instance_id),
        ];
        if let Some((name, _)) = required.iter().find(|(_, value)| value.trim().is_empty()) {
            return Err(format!("managed daemon {name} must not be empty"));
        }
        Ok(Self {
            bind_addr,
            store_path: PathBuf::from(inputs.store_path),
            managed: Some(ManagedDaemonConfig {
                runtime_record_path: PathBuf::from(inputs.runtime_record_path),
                lifecycle_control_endpoint: PathBuf::from(inputs.lifecycle_control_endpoint),
                lifecycle_credential: inputs.lifecycle_credential,
                daemon_instance_id: inputs.daemon_instance_id,
            }),
        })
    }

    /// Resolves process configuration, preserving manual environment compatibility.
    ///
    /// Managed inputs are explicit and therefore take precedence over all ambient settings.
    ///
    /// # Errors
    ///
    /// Returns an error when the selected configuration is invalid.
    pub fn from_process(
        flag_bind_addr: Option<&str>,
        managed: Option<ManagedLaunchInputs>,
    ) -> Result<Self, String> {
        match managed {
            Some(inputs) => Self::managed(inputs),
            None => Self::resolve(flag_bind_addr, env::var("FORGE_BIND_ADDR").ok().as_deref()),
        }
    }
}

/// Owns the application and exposes it through the daemon transport adapters.
#[derive(Clone)]
pub struct Daemon {
    application: Arc<Application>,
    management: ManagementStatus,
}

impl Daemon {
    /// Creates a manual daemon around the shared application boundary.
    #[must_use]
    pub fn new(application: Application) -> Self {
        Self::with_daemon_instance_id(application, None)
    }

    /// Creates a daemon that reports the supplied managed-launch ownership ID.
    #[must_use]
    pub fn with_daemon_instance_id(
        application: Application,
        daemon_instance_id: Option<String>,
    ) -> Self {
        Self {
            application: Arc::new(application),
            management: ManagementStatus::new(
                RevisionIdentity::from(forge_build_info::current()),
                daemon_instance_id,
            ),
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

fn application_from_config(config: &DaemonConfig) -> Result<Application, String> {
    let open = || SqliteProjectRepository::open(&config.store_path).map_err(|error| error.message);
    Ok(Application::with_managed_worktrees(
        Box::new(open()?),
        Box::new(open()?),
        Box::new(GitWorktreeAdapter),
        Box::new(GitInspector),
    )
    .with_workspace_repository(Box::new(open()?)))
}

#[async_trait]
impl SystemApiServer for Daemon {
    async fn status(&self) -> RpcResult<SystemStatusResponse> {
        Ok(SystemStatusResponse::new(
            &self.application.status(),
            self.management.clone(),
        ))
    }
}

#[async_trait]
impl WorktreeApiServer for Daemon {
    async fn setup_hook_set(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<SetProjectSetupHookRequest>,
    ) -> RpcResult<()> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        self.record_application(&selection, std::slice::from_mut(&mut request.project_slug))?;
        self.application
            .set_project_setup_hook(&request.project_slug, request.hook.as_deref())
            .map_err(rpc_error)
    }
    async fn setup_hook_show(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<
            forge_records_rpc::ShowProjectSetupHookRequest,
        >,
    ) -> RpcResult<forge_records_rpc::ProjectSetupHookResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        self.record_application(&selection, std::slice::from_mut(&mut request.project_slug))?;
        let hook = self
            .application
            .project_setup_hook(&request.project_slug)
            .map_err(rpc_error)?;
        Ok(forge_records_rpc::ProjectSetupHookResponse {
            project_slug: request.project_slug,
            hook,
        })
    }
    async fn create(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<CreateManagedWorktreeRequest>,
    ) -> RpcResult<ManagedWorktreeResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .show_record(request.record_id)
            .map_err(rpc_error)?;
        self.application
            .create_managed_worktree(
                request.record_id,
                request.branch.as_deref(),
                request.base.as_deref(),
            )
            .and_then(|_| self.application.managed_worktree_info(request.record_id))
            .map(Into::into)
            .map_err(rpc_error)
    }
    async fn recover(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ManagedWorktreeResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .show_record(request.id)
            .map_err(rpc_error)?;
        self.application
            .recover_managed_worktree(request.id)
            .and_then(|_| self.application.managed_worktree_info(request.id))
            .map(Into::into)
            .map_err(rpc_error)
    }
    async fn info(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ManagedWorktreeResponse> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .show_record(request.id)
            .map_err(rpc_error)?;
        self.application
            .managed_worktree_info(request.id)
            .map(Into::into)
            .map_err(rpc_error)
    }
    async fn list(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<ListManagedWorktreesRequest>,
    ) -> RpcResult<ListManagedWorktreesResponse> {
        let forge_records_rpc::SelectedRecordRequest { selection, .. } = request;
        let workspace = self.record_workspace(&selection, &mut [])?;
        self.application
            .list_workspace_managed_worktrees(&workspace)
            .map(|worktrees| ListManagedWorktreesResponse {
                worktrees: worktrees.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }
    async fn remove(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<RemoveManagedWorktreeRequest>,
    ) -> RpcResult<()> {
        let forge_records_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .show_record(request.record_id)
            .map_err(rpc_error)?;
        self.application
            .remove_managed_worktree(request.record_id, request.force)
            .map_err(rpc_error)
    }
    async fn doctor(
        &self,
        request: forge_records_rpc::SelectedRecordRequest<ListManagedWorktreesRequest>,
    ) -> RpcResult<forge_records_rpc::WorktreeDoctorResponse> {
        let forge_records_rpc::SelectedRecordRequest { selection, .. } = request;
        let workspace = self.record_workspace(&selection, &mut [])?;
        self.application
            .doctor_workspace_managed_worktrees(&workspace)
            .map(Into::into)
            .map_err(rpc_error)
    }
}

#[async_trait]
impl RecordApiServer for Daemon {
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

impl Daemon {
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
impl ProjectApiServer for Daemon {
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

/// Builds the single listener's router, including the browser and typed RPC services.
///
/// # Panics
///
/// Panics if the statically defined RPC method sets overlap.
pub fn router(daemon: Daemon) -> Router {
    let browser = browser::router(daemon.application.clone());
    let mut methods = SystemApiServer::into_rpc(daemon.clone());
    methods
        .merge(forge_records_rpc::WorkspaceApiServer::into_rpc(
            daemon.clone(),
        ))
        .expect("Workspace RPC methods are unique");
    methods
        .merge(ProjectApiServer::into_rpc(daemon.clone()))
        .expect("RPC method names must not overlap");
    methods
        .merge(WorktreeApiServer::into_rpc(daemon.clone()))
        .expect("RPC method names must not overlap");
    methods
        .merge(RecordApiServer::into_rpc(daemon))
        .expect("RPC method names must not overlap");
    let service_builder = Server::builder().to_service_builder();
    let (stop_handle, server_handle) = stop_channel();
    let server_handle = Arc::new(server_handle);

    Router::new()
        .merge(browser)
        .route(
            "/assets/htmx.min.js",
            get(|| async {
                (
                    [(
                        header::CONTENT_TYPE,
                        "application/javascript; charset=utf-8",
                    )],
                    include_str!("../assets/htmx.min.js"),
                )
            }),
        )
        .route(
            "/rpc",
            post(move |request: Request| {
                let rpc_service = service_builder
                    .clone()
                    .build(methods.clone(), stop_handle.clone());
                let server_handle = Arc::clone(&server_handle);
                async move {
                    let _keep_server_handle_alive = server_handle;
                    rpc_service
                        .oneshot(request)
                        .await
                        .map(|response| response.map(Body::new))
                        .map_err(|error| {
                            warn!(%error, "RPC service request failed");
                            StatusCode::INTERNAL_SERVER_ERROR
                        })
                }
            }),
        )
}

/// Runs the daemon until Ctrl-C or SIGTERM requests graceful shutdown.
///
/// The daemon only answers requests: it starts no work and contacts no provider by itself.
///
/// # Errors
///
/// Returns an error when another daemon owns the configured store, or when the
/// listener cannot bind or serve connections.
pub async fn serve(config: DaemonConfig) -> Result<(), std::io::Error> {
    let _store_lock = StoreOwnershipLock::acquire(&config.store_path)?;
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    let address = listener.local_addr()?;
    if !address.ip().is_loopback() {
        warn!(%address, "remote daemon binding is unauthenticated; use only a trusted private network");
    }
    info!(%address, "Forge daemon listening");

    let application = application_from_config(&config).map_err(std::io::Error::other)?;
    let daemon_instance_id = config
        .managed
        .as_ref()
        .map(|managed| managed.daemon_instance_id.clone());
    let daemon = Daemon::with_daemon_instance_id(application, daemon_instance_id);
    let lifecycle_shutdown = match config.managed.as_ref() {
        Some(managed) => Some(bind_lifecycle_control(managed)?),
        None => None,
    };
    axum::serve(
        listener,
        router(daemon).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(wait_for_shutdown(lifecycle_shutdown))
    .await
}

/// Retains the exclusive advisory lock that gives a daemon sole ownership of a store.
///
/// The lock is intentionally separate from SQLite itself: direct SQLite writers remain
/// possible, while a second Forge daemon is rejected before it can bind a listener.
#[derive(Debug)]
struct StoreOwnershipLock {
    _file: fs::File,
}

impl StoreOwnershipLock {
    fn acquire(store_path: &Path) -> io::Result<Self> {
        let mut lock_path = store_path.as_os_str().to_os_string();
        lock_path.push(".lock");
        let lock_path = PathBuf::from(lock_path);
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        file.try_lock_exclusive().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "could not acquire exclusive daemon ownership lock `{}` for store `{}`: {error}",
                    lock_path.display(),
                    store_path.display()
                ),
            )
        })?;
        Ok(Self { _file: file })
    }
}

async fn wait_for_shutdown(lifecycle_shutdown: Option<LifecycleControl>) {
    match lifecycle_shutdown {
        Some(control) => tokio::select! {
            () = shutdown_signal() => {},
            result = control.wait_for_authenticated_shutdown() => match result {
                Ok(()) => info!("authenticated lifecycle shutdown received; shutting down Forge daemon"),
                Err(error) => warn!(%error, "lifecycle control endpoint failed; shutting down Forge daemon"),
            },
        },
        None => shutdown_signal().await,
    }
}

/// A per-managed-daemon local lifecycle listener. It is deliberately separate
/// from the public HTTP/JSON-RPC listener.
enum LifecycleControl {
    #[cfg(unix)]
    Unix {
        listener: tokio::net::UnixListener,
        endpoint: PathBuf,
        credential: String,
    },
    #[cfg(windows)]
    Windows {
        endpoint: String,
        credential: String,
    },
}

impl LifecycleControl {
    async fn wait_for_authenticated_shutdown(self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix {
                listener,
                endpoint,
                credential,
            } => {
                struct Cleanup(PathBuf);
                impl Drop for Cleanup {
                    fn drop(&mut self) {
                        if let Err(error) = fs::remove_file(&self.0)
                            && error.kind() != io::ErrorKind::NotFound
                        {
                            warn!(%error, endpoint = %self.0.display(), "failed to remove lifecycle control endpoint");
                        }
                    }
                }
                let _cleanup = Cleanup(endpoint);
                loop {
                    let (mut stream, _) = listener.accept().await?;
                    if credential_matches(&mut stream, &credential).await? {
                        return Ok(());
                    }
                    warn!("rejected lifecycle shutdown request with invalid credential");
                }
            }
            #[cfg(windows)]
            Self::Windows {
                endpoint,
                credential,
            } => {
                use tokio::net::windows::named_pipe::ServerOptions;
                loop {
                    let mut pipe = ServerOptions::new().create(&endpoint)?;
                    pipe.connect().await?;
                    if credential_matches(&mut pipe, &credential).await? {
                        return Ok(());
                    }
                    warn!("rejected lifecycle shutdown request with invalid credential");
                }
            }
        }
    }
}

async fn credential_matches<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    credential: &str,
) -> io::Result<bool> {
    let mut request = Vec::with_capacity(credential.len() + 1);
    loop {
        let mut byte = [0_u8; 1];
        if reader.read(&mut byte).await? == 0 {
            return Ok(false);
        }
        if byte[0] == b'\n' {
            break;
        }
        if request.len() >= 4096 {
            return Ok(false);
        }
        request.push(byte[0]);
    }
    Ok(request == credential.as_bytes())
}

fn bind_lifecycle_control(managed: &ManagedDaemonConfig) -> io::Result<LifecycleControl> {
    #[cfg(unix)]
    {
        let listener = tokio::net::UnixListener::bind(&managed.lifecycle_control_endpoint)?;
        info!(endpoint = %managed.lifecycle_control_endpoint.display(), "Forge lifecycle control listening");
        Ok(LifecycleControl::Unix {
            listener,
            endpoint: managed.lifecycle_control_endpoint.clone(),
            credential: managed.lifecycle_credential.clone(),
        })
    }
    #[cfg(windows)]
    {
        let endpoint = managed
            .lifecycle_control_endpoint
            .to_string_lossy()
            .into_owned();
        if endpoint.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "lifecycle control endpoint must not be empty",
            ));
        }
        Ok(LifecycleControl::Windows {
            endpoint,
            credential: managed.lifecycle_credential.clone(),
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = managed;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "local lifecycle control is unsupported on this platform",
        ))
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl-C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => info!("Ctrl-C received; shutting down Forge daemon"),
        () = terminate => info!("SIGTERM received; shutting down Forge daemon"),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, Ipv4Addr, SocketAddr},
        path::{Path, PathBuf},
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    #[cfg(unix)]
    use tokio::io::AsyncWriteExt;

    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
    };
    use forge_records_app::{Application, Project, RegistrationError, RepositoryInspector};
    use forge_records_rpc::{
        DoneRecordRequest, EditRecordRequest, ListRecordsRequest,
        OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
        OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
        ProjectApiClient, ProjectHereRequest, ProjectScopeRequest, RecordApiClient,
        RecordIdRequest, RegisterProjectRequest, SystemApiClient, SystemApiServer,
    };
    use forge_records_store::SqliteProjectRepository;
    use jsonrpsee::http_client::HttpClientBuilder;
    use tower::ServiceExt;

    use super::{
        DEFAULT_BIND_ADDR, Daemon, DaemonConfig, ManagedLaunchInputs, StoreOwnershipLock, router,
        serve,
    };

    struct TestInspector;

    impl RepositoryInspector for TestInspector {
        fn inspect(&self, folder: &Path) -> Result<Project, RegistrationError> {
            Ok(Project {
                reference: String::new(),
                workspace_id: String::new(),
                slug: String::new(),
                project_root: PathBuf::from(folder),
                origin_url: "https://example.test/origin.git".into(),
            })
        }
    }

    fn test_application() -> Application {
        let db = std::env::temp_dir().join(format!(
            "forge-server-rpc-{}-{}.sqlite",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let workspace = SqliteProjectRepository::open(&db).unwrap();
        forge_records_app::WorkspaceRepository::create_workspace(
            &workspace,
            "test",
            "Test",
            Path::new("/"),
        )
        .unwrap();
        Application::new(
            Box::new(SqliteProjectRepository::open(&db).unwrap()),
            Box::new(TestInspector),
        )
        .with_workspace_repository(Box::new(workspace))
    }

    /// Acquires a store lock that the caller has just released, waiting up to a second.
    ///
    /// The lock belongs to the open file, and a child another test thread forks while the lock
    /// is held shares that file until it execs. So a released lock can stay held for a moment,
    /// and no event marks the moment it frees. A lock that is never released still fails here,
    /// with the last error.
    fn acquire_once_released(store_path: &Path) -> std::io::Result<StoreOwnershipLock> {
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match StoreOwnershipLock::acquire(store_path) {
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                result => return result,
            }
        }
    }

    #[test]
    fn store_ownership_lock_rejects_a_second_owner_and_releases_for_a_later_one() {
        let store_path = std::env::temp_dir().join(format!(
            "forge-daemon-ownership-{}-{}.sqlite3",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = StoreOwnershipLock::acquire(&store_path).unwrap();
        let error = StoreOwnershipLock::acquire(&store_path).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exclusive daemon ownership lock")
        );
        drop(first);
        let later_owner = acquire_once_released(&store_path).unwrap();
        drop(later_owner);
        std::fs::remove_file(format!("{}.lock", store_path.display())).unwrap();
    }

    #[tokio::test]
    async fn duplicate_store_owner_is_rejected_before_listener_binding() {
        let store_path = std::env::temp_dir().join(format!(
            "forge-daemon-startup-{}-{}.sqlite3",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = StoreOwnershipLock::acquire(&store_path).unwrap();
        // Hold the address for the whole `serve` call. A daemon that bound its
        // listener before taking the ownership lock would fail with an
        // address-in-use error instead of the lock error asserted below. Don't
        // release the port and re-bind it afterwards: that races parallel tests.
        let held_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let bind_addr = held_listener.local_addr().unwrap();

        let error = serve(DaemonConfig {
            bind_addr,
            store_path: store_path.clone(),
            managed: None,
        })
        .await
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exclusive daemon ownership lock"),
            "expected the ownership-lock error before any bind, got: {error}"
        );
        drop(held_listener);
        drop(first);
        std::fs::remove_file(format!("{}.lock", store_path.display())).unwrap();
    }

    #[test]
    fn bind_configuration_prioritizes_flag_then_environment_then_default() {
        assert_eq!(
            DaemonConfig::resolve(Some("127.0.0.1:45004"), Some("127.0.0.1:45005"))
                .unwrap()
                .bind_addr,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 45004)
        );
        assert_eq!(
            DaemonConfig::resolve(None, Some("127.0.0.1:45005"))
                .unwrap()
                .bind_addr,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 45005)
        );
        assert_eq!(
            DaemonConfig::resolve(None, None)
                .unwrap()
                .bind_addr
                .to_string(),
            DEFAULT_BIND_ADDR
        );
    }

    #[test]
    fn managed_configuration_is_explicit_and_rejects_invalid_inputs() {
        let inputs = ManagedLaunchInputs {
            bind_addr: "127.0.0.1:45004".into(),
            store_path: "managed.sqlite3".into(),
            runtime_record_path: "runtime.json".into(),
            lifecycle_control_endpoint: "control.sock".into(),
            lifecycle_credential: "credential".into(),
            daemon_instance_id: "instance-123".into(),
        };
        let config =
            DaemonConfig::from_process(Some("127.0.0.1:45005"), Some(inputs.clone())).unwrap();
        assert_eq!(config.bind_addr.to_string(), "127.0.0.1:45004");
        assert_eq!(config.store_path, PathBuf::from("managed.sqlite3"));
        let managed = config.managed.unwrap();
        assert_eq!(managed.daemon_instance_id, "instance-123");
        assert_eq!(managed.lifecycle_credential(), "credential");

        let error = DaemonConfig::managed(ManagedLaunchInputs {
            bind_addr: "not-an-address".into(),
            store_path: "managed.sqlite3".into(),
            runtime_record_path: "runtime.json".into(),
            lifecycle_control_endpoint: "control.sock".into(),
            lifecycle_credential: "credential".into(),
            daemon_instance_id: "instance-123".into(),
        })
        .unwrap_err();
        assert!(error.contains("invalid managed daemon bind address"));

        let error = DaemonConfig::managed(ManagedLaunchInputs {
            bind_addr: "127.0.0.1:45004".into(),
            store_path: String::new(),
            runtime_record_path: "runtime.json".into(),
            lifecycle_control_endpoint: "control.sock".into(),
            lifecycle_credential: "credential".into(),
            daemon_instance_id: "instance-123".into(),
        })
        .unwrap_err();
        assert_eq!(error, "managed daemon store path must not be empty");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn lifecycle_control_rejects_wrong_credentials_then_gracefully_stops_and_cleans_up() {
        let unique = format!(
            "forge-lifecycle-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let directory = std::env::temp_dir().join(unique);
        std::fs::create_dir(&directory).unwrap();
        let endpoint = directory.join("control.sock");
        let config = DaemonConfig::managed(ManagedLaunchInputs {
            bind_addr: "127.0.0.1:0".into(),
            store_path: directory
                .join("forge.sqlite3")
                .to_string_lossy()
                .into_owned(),
            runtime_record_path: directory
                .join("runtime.json")
                .to_string_lossy()
                .into_owned(),
            lifecycle_control_endpoint: endpoint.to_string_lossy().into_owned(),
            lifecycle_credential: "expected-credential".into(),
            daemon_instance_id: "instance-123".into(),
        })
        .unwrap();
        let mut server = tokio::spawn(serve(config));

        for _ in 0..100 {
            if endpoint.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(endpoint.exists(), "lifecycle endpoint was not created");
        let mut wrong = tokio::net::UnixStream::connect(&endpoint).await.unwrap();
        wrong.write_all(b"wrong-credential\n").await.unwrap();
        drop(wrong);
        assert!(endpoint.exists());
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut server)
                .await
                .is_err()
        );

        let mut accepted = tokio::net::UnixStream::connect(&endpoint).await.unwrap();
        accepted.write_all(b"expected-credential\n").await.unwrap();
        drop(accepted);
        server.await.unwrap().unwrap();
        assert!(!endpoint.exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn managed_daemon_status_reports_the_launch_instance_id() {
        let daemon =
            Daemon::with_daemon_instance_id(test_application(), Some("instance-123".into()));
        let status = daemon.status().await.unwrap();
        assert_eq!(
            status.management.daemon_instance_id.as_deref(),
            Some("instance-123")
        );
        assert_eq!(
            status.management.revision_identity,
            forge_records_rpc::RevisionIdentity::from(forge_build_info::current())
        );
    }

    #[tokio::test]
    async fn browser_routes_render_shared_status_without_cors() {
        let response = router(Daemon::new(test_application()))
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert!(
            response
                .headers()
                .get("access-control-allow-origin")
                .is_none()
        );
        let page = String::from_utf8(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(page.contains("src=\"/assets/htmx.min.js\""));
        assert!(page.contains("hx-get=\"/status\""));
        assert!(page.contains("forge"));

        let response = router(Daemon::new(test_application()))
            .oneshot(
                Request::builder()
                    .uri("/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert!(
            response
                .headers()
                .get("access-control-allow-origin")
                .is_none()
        );
        let fragment = String::from_utf8(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(fragment.contains("id=\"status\""));
        assert!(fragment.contains("forge"));
        assert!(fragment.contains("0.1.0"));
    }

    #[tokio::test]
    async fn htmx_asset_is_served_locally_with_javascript_content_type() {
        let response = router(Daemon::new(test_application()))
            .oneshot(
                Request::builder()
                    .uri("/assets/htmx.min.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/javascript; charset=utf-8"
        );
        let asset = String::from_utf8(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(asset.starts_with("var htmx="));
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn typed_rpc_client_round_trips_through_the_listener() {
        fn selected<T>(record: T) -> forge_records_rpc::SelectedRecordRequest<T> {
            forge_records_rpc::SelectedRecordRequest::selected("test", record)
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router(Daemon::new(test_application())))
                .await
                .unwrap();
        });

        let client = HttpClientBuilder::default()
            .build(format!("http://{address}/rpc"))
            .unwrap();
        let status = client.status().await.unwrap();
        assert_eq!(status.name, "forge");
        assert!(status.ready);
        let folder = std::fs::canonicalize(format!("{}/../../..", env!("CARGO_MANIFEST_DIR")))
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let project = client
            .register(RegisterProjectRequest {
                folder: folder.clone(),
                slug: "server-test-project".into(),
                workspace: Some("test".into()),
                cwd: folder.clone(),
            })
            .await
            .unwrap();
        assert_eq!(project.slug, "server-test-project");
        assert_eq!(project.project_root, folder);
        let here = client
            .here(ProjectHereRequest {
                folder: format!("{folder}/crates"),
                workspace: None,
                project: None,
            })
            .await
            .unwrap();
        assert_eq!(here, project);

        let record = client
            .open(selected(OpenRecordRequest {
                body: "A daemon-backed Record".into(),
                project_scope: ProjectScopeRequest {
                    project_slugs: vec![project.reference.clone()],
                },
                generated_by_ids: vec![],
            }))
            .await
            .unwrap();
        assert_eq!(record.id, 1);
        assert_eq!(record.status, "open");
        assert_eq!(
            record.project_scope.project_slugs,
            std::slice::from_ref(&project.reference)
        );
        let updates = client
            .updates(selected(RecordIdRequest { id: record.id }))
            .await
            .unwrap();
        assert_eq!(updates.updates.len(), 1);
        assert_eq!(updates.updates[0].kind, "created");
        assert_eq!(
            client
                .list(selected(ListRecordsRequest {
                    project_slug: Some(project.reference.clone()),
                    status: Some("open".into()),
                    record_type: None,
                }))
                .await
                .unwrap()
                .records,
            vec![record.clone()]
        );
        let spec = client
            .open_spec(selected(OpenSpecRequest {
                body: "A daemon-backed Spec".into(),
                project_slug: project.reference.clone(),
                generated_by_ids: vec![],
            }))
            .await
            .unwrap();
        assert_eq!(spec.record_type, "spec");
        let task = client
            .open_task_under_spec(selected(OpenTaskUnderSpecRequest {
                body: "A daemon-backed Task".into(),
                spec_id: spec.id,
                generated_by_ids: vec![],
            }))
            .await
            .unwrap();
        assert_eq!(task.record_type, "task");
        assert_eq!(task.project_scope, spec.project_scope);
        assert_eq!(task.relationships[0].parent_id, spec.id);
        assert_eq!(
            client
                .open_task(selected(OpenTaskRequest {
                    body: "Standalone daemon-backed Task".into(),
                    project_slug: None,
                    generated_by_ids: vec![],
                }))
                .await
                .unwrap()
                .record_type,
            "task"
        );
        let wayfinder = client
            .open_wayfinder(selected(OpenWayfinderRequest {
                body: "A daemon-backed Wayfinder".into(),
                project_scope: ProjectScopeRequest {
                    project_slugs: vec![project.reference.clone()],
                },
                generated_by_ids: vec![],
            }))
            .await
            .unwrap();
        let wayfinder_task = client
            .open_task_under_wayfinder(selected(OpenTaskUnderWayfinderRequest {
                body: "A scoped daemon-backed Task".into(),
                wayfinder_id: wayfinder.id,
                project_slug: None,
                generated_by_ids: vec![],
            }))
            .await
            .unwrap();
        assert_eq!(wayfinder.record_type, "wayfinder");
        assert_eq!(wayfinder_task.project_scope, wayfinder.project_scope);
        assert_eq!(wayfinder_task.relationships[0].parent_id, wayfinder.id);
        let grilling = client
            .open_grilling_under_wayfinder(selected(OpenGrillingUnderWayfinderRequest {
                body: "A daemon-backed Grilling".into(),
                wayfinder_id: wayfinder.id,
                project_scope: None,
                generated_by_ids: vec![],
            }))
            .await
            .unwrap();
        assert_eq!(grilling.record_type, "grilling");
        assert_eq!(grilling.project_scope, wayfinder.project_scope);
        assert_eq!(grilling.relationships[0].parent_id, wayfinder.id);
        let wayfinders = client
            .list(selected(ListRecordsRequest {
                project_slug: Some(project.reference.clone()),
                status: None,
                record_type: Some("wayfinder".into()),
            }))
            .await
            .unwrap();
        assert_eq!(wayfinders.records.len(), 1);
        assert_eq!(wayfinders.records[0].id, wayfinder.id);
        assert_eq!(wayfinders.records[0].record_type, "wayfinder");
        let specs = client
            .list(selected(ListRecordsRequest {
                project_slug: None,
                status: None,
                record_type: Some("spec".into()),
            }))
            .await
            .unwrap();
        assert_eq!(specs.records.len(), 1);
        assert_eq!(specs.records[0].id, spec.id);
        assert_eq!(specs.records[0].record_type, "spec");
        assert!(
            client
                .open_task_under_spec(selected(OpenTaskUnderSpecRequest {
                    body: "Invalid child".into(),
                    spec_id: record.id,
                    generated_by_ids: vec![],
                }))
                .await
                .is_err()
        );
        assert!(
            client
                .list(selected(ListRecordsRequest {
                    project_slug: None,
                    status: None,
                    record_type: Some("invalid".into()),
                }))
                .await
                .is_err()
        );
        let edited = client
            .edit(selected(EditRecordRequest {
                id: record.id,
                body: "Revised Record".into(),
            }))
            .await
            .unwrap();
        assert_eq!(edited.body, "Revised Record");
        let in_progress = client
            .start(selected(RecordIdRequest { id: record.id }))
            .await
            .unwrap();
        assert_eq!(in_progress.status, "in_progress");
        let done = client
            .done(selected(DoneRecordRequest {
                id: record.id,
                completion_resolution: Some("complete".into()),
            }))
            .await
            .unwrap();
        assert_eq!(done.completion_resolution.as_deref(), Some("complete"));
        assert!(
            client
                .start(selected(RecordIdRequest { id: record.id }))
                .await
                .is_err()
        );
        assert_eq!(
            client
                .open(selected(OpenRecordRequest {
                    body: "Unscoped".into(),
                    project_scope: ProjectScopeRequest {
                        project_slugs: vec![],
                    },
                    generated_by_ids: vec![],
                }))
                .await
                .unwrap()
                .project_scope
                .project_slugs,
            Vec::<String>::new()
        );

        server.abort();
    }

    #[tokio::test]
    async fn subscription_interfaces_are_removed() {
        let daemon = Daemon::new(test_application());
        let response = router(daemon.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/agent-assignments/removed/record-update-subscriptions/1/events")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        for method in [
            "agentSubscription_create",
            "agentSubscription_renew",
            "agentSubscription_delete",
        ] {
            let response = router(daemon.clone()).oneshot(Request::builder()
                .method("POST").uri("/rpc").header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::json!({"jsonrpc":"2.0", "id":1, "method":method, "params":[{}]}).to_string())).unwrap()).await.unwrap();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let result: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(result["error"]["code"], -32601, "{method}");
        }
    }
}
