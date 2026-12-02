//! Daemon composition root and HTTP adapters.
//!
//! The daemon listens on loopback by default. Binding it to a remote address
//! exposes an unauthenticated service, so use that only on a trusted private network.

mod browser;
mod stacks;
#[cfg(test)]
mod test_projects;
mod workspaces;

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
use forge_app::{
    Application, ManagedWorktreeAdapter, Project, RecordStatus, RecordType, RegistrationError,
    RepositoryInspector, WorktreeSafetyAssessment,
};
use forge_rpc::{
    AddRecordCommentRequest, CreateManagedWorktreeRequest, DeleteRecordCommentRequest,
    DoctorManagedWorktreesRequest, DoneRecordRequest, EditRecordRequest,
    ListManagedWorktreesRequest, ListManagedWorktreesResponse, ListRecordCommentsResponse,
    ListRecordUpdatesResponse, ListRecordsRequest, ListRecordsResponse, ManagedWorktreeResponse,
    ManagementStatus, OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest,
    OpenTaskRequest, OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
    ProjectApiServer, ProjectHereRequest, ProjectHereResponse, RecordApiServer, RecordIdRequest,
    RecordResponse, RegisterProjectRequest, RegisterProjectResponse, RelateRecordRequest,
    RemoveManagedWorktreeRequest, RevisionIdentity, SetProjectSetupHookRequest, SystemApiServer,
    SystemStatusResponse, WorktreeApiServer,
};
use forge_store::SqliteProjectRepository;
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

mod assignment;

/// Owns the application and exposes it through the daemon transport adapters.
#[derive(Clone)]
pub struct Daemon {
    application: Arc<Application>,
    management: ManagementStatus,
    capability_secret_root: Option<PathBuf>,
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
            capability_secret_root: None,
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

    fn head_commit(&self, folder: &Path) -> Result<String, RegistrationError> {
        git(folder, &["rev-parse", "HEAD"]).map_err(|()| {
            RegistrationError::new(
                "base-commit-unavailable",
                "could not resolve Project root HEAD",
            )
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

/// Server-only adapter for Git worktree lifecycle and platform-shell setup hooks.
pub struct GitWorktreeAdapter;

impl ManagedWorktreeAdapter for GitWorktreeAdapter {
    fn validate_recovery(
        &self,
        repository: &Path,
        path: &Path,
        branch: &str,
        base: &str,
    ) -> Result<(), RegistrationError> {
        let invalid = || {
            RegistrationError::new(
                "worktree-recovery-invalid",
                "Existing worktree does not match the expected repository, path, branch, and base commit",
            )
        };
        let actual_path = fs::canonicalize(path).map_err(|_| invalid())?;
        let root = git(path, &["rev-parse", "--show-toplevel"]).map_err(|()| invalid())?;
        if fs::canonicalize(root).map_err(|_| invalid())? != actual_path {
            return Err(invalid());
        }
        let repo_common = git(
            repository,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .map_err(|()| invalid())?;
        let tree_common = git(
            path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .map_err(|()| invalid())?;
        if fs::canonicalize(repo_common).map_err(|_| invalid())?
            != fs::canonicalize(tree_common).map_err(|_| invalid())?
        {
            return Err(invalid());
        }
        if git(path, &["symbolic-ref", "--short", "HEAD"]).map_err(|()| invalid())? != branch {
            return Err(invalid());
        }
        git(path, &["merge-base", "--is-ancestor", base, "HEAD"]).map_err(|()| invalid())?;
        Ok(())
    }
    fn create(
        &self,
        repository: &Path,
        path: &Path,
        branch: &str,
        base: &str,
    ) -> Result<(), RegistrationError> {
        git(
            repository,
            &[
                "worktree",
                "add",
                "-b",
                branch,
                &path.to_string_lossy(),
                base,
            ],
        )
        .map(|_| ())
        .map_err(|()| {
            RegistrationError::new(
                "managed-worktree-invalid",
                "could not create Managed Worktree",
            )
        })
    }

    fn remove(&self, path: &Path, force: bool) -> Result<(), RegistrationError> {
        if !path.exists() {
            return Ok(());
        }
        let path = path.to_string_lossy();
        let arguments = if force {
            vec!["worktree", "remove", "--force", &path]
        } else {
            vec!["worktree", "remove", &path]
        };
        match git(Path::new(&*path), &arguments) {
            Ok(_) => Ok(()),
            Err(()) if force => fs::remove_dir_all(&*path).map_err(|_| {
                RegistrationError::new(
                    "managed-worktree-invalid",
                    "could not remove Managed Worktree",
                )
            }),
            Err(()) => Err(RegistrationError::new(
                "managed-worktree-invalid",
                "could not remove Managed Worktree",
            )),
        }
    }

    fn assess(&self, path: &Path) -> WorktreeSafetyAssessment {
        let mut facts = Vec::new();
        let mut blockers = Vec::new();
        if !path.is_dir() {
            return WorktreeSafetyAssessment {
                facts: vec!["checkout-missing".into()],
                blockers: vec!["checkout-missing".into()],
                removable: false,
            };
        }
        if !path.join(".git").is_file()
            || git(path, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Ok("true")
            || git(path, &["rev-parse", "--show-toplevel"])
                .ok()
                .and_then(|root| fs::canonicalize(root).ok())
                != fs::canonicalize(path).ok()
        {
            return WorktreeSafetyAssessment {
                facts: vec!["git-metadata-invalid".into()],
                blockers: vec!["git-metadata-invalid".into()],
                removable: false,
            };
        }
        // Repository config must not hide untracked work. Index trust flags can
        // suppress tracked-byte checks; classify them conservatively as dirty.
        let status = git(
            path,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ],
        )
        .and_then(|status| git(path, &["ls-files", "-v", "-z"]).map(|files| (status, files)));
        match status {
            Ok((status, files))
                if status.is_empty()
                    && !files.split('\0').any(|entry| {
                        entry.starts_with('S')
                            || entry.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    }) =>
            {
                facts.push("clean".into());
            }
            Ok(_) => {
                facts.push("dirty".into());
                blockers.push("dirty");
            }
            Err(()) => {
                facts.push("git-metadata-invalid".into());
                blockers.push("git-metadata-invalid");
            }
        }
        if git(
            path,
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
        )
        .is_err()
        {
            facts.push("upstream-unresolvable".into());
            blockers.push("upstream-unresolvable");
        } else if let Ok(counts) = git(
            path,
            &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
        ) {
            let values: Vec<_> = counts.split_whitespace().collect();
            if let [behind, ahead] = values.as_slice() {
                if *behind != "0" {
                    facts.push(format!("behind:{behind}"));
                }
                if *ahead != "0" {
                    facts.push(format!("ahead:{ahead}"));
                    blockers.push("ahead");
                }
            } else {
                facts.push("upstream-unresolvable".into());
                blockers.push("upstream-unresolvable");
            }
        } else {
            facts.push("upstream-unresolvable".into());
            blockers.push("upstream-unresolvable");
        }
        WorktreeSafetyAssessment {
            removable: blockers.is_empty(),
            facts,
            blockers: blockers.into_iter().map(str::to_owned).collect(),
        }
    }

    fn run_setup_hook(
        &self,
        path: &Path,
        hook: &str,
        project_slug: &str,
        record_id: u64,
        branch: &str,
        base: &str,
    ) -> Result<(), RegistrationError> {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", hook]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", hook]);
            command
        };
        let status = command
            .current_dir(path)
            .env("FORGE_PROJECT_SLUG", project_slug)
            .env("FORGE_RECORD_ID", record_id.to_string())
            .env("FORGE_WORKTREE_PATH", path)
            .env("FORGE_BRANCH", branch)
            .env("FORGE_BASE", base)
            .status()
            .map_err(|_| {
                RegistrationError::new("setup-hook-failed", "could not run Project Setup Hook")
            })?;
        if status.success() {
            Ok(())
        } else {
            Err(RegistrationError::new(
                "setup-hook-failed",
                "Project Setup Hook failed",
            ))
        }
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
    Ok(Application::with_managed_worktrees_and_assignments(
        Box::new(open()?),
        Box::new(open()?),
        Box::new(GitWorktreeAdapter),
        Box::new(open()?),
        Box::new(GitInspector),
    )
    .with_stack_hosting(Box::new(stacks::GitHubStackHosting))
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
        request: forge_rpc::SelectedRecordRequest<SetProjectSetupHookRequest>,
    ) -> RpcResult<()> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        self.record_application(&selection, std::slice::from_mut(&mut request.project_slug))?;
        self.application
            .set_project_setup_hook(&request.project_slug, request.hook.as_deref())
            .map_err(rpc_error)
    }
    async fn create(
        &self,
        request: forge_rpc::SelectedRecordRequest<CreateManagedWorktreeRequest>,
    ) -> RpcResult<ManagedWorktreeResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .show_record(request.record_id)
            .map_err(rpc_error)?;
        let result = self
            .application
            .create_managed_worktree(request.record_id, &request.branch, &request.base)
            .and_then(|_| self.application.managed_worktree_info(request.record_id));
        // Preparation failure can commit a durable Task Comment while returning its error.
        result.map(Into::into).map_err(rpc_error)
    }
    async fn recover(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecoverManagedWorktreeRequest>,
    ) -> RpcResult<ManagedWorktreeResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .show_record(request.record_id)
            .map_err(rpc_error)?;
        self.application
            .recover_managed_worktree(request.record_id, request.confirm_no_active_agent)
            .and_then(|_| self.application.managed_worktree_info(request.record_id))
            .map(Into::into)
            .map_err(rpc_error)
    }
    async fn info(
        &self,
        request: forge_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ManagedWorktreeResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<ListManagedWorktreesRequest>,
    ) -> RpcResult<ListManagedWorktreesResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let workspace = self.record_workspace(&selection, &mut [])?;
        self.application
            .list_workspace_managed_worktrees(&workspace, request.include_all)
            .map(|worktrees| ListManagedWorktreesResponse {
                worktrees: worktrees.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }
    async fn remove(
        &self,
        request: forge_rpc::SelectedRecordRequest<RemoveManagedWorktreeRequest>,
    ) -> RpcResult<()> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<DoctorManagedWorktreesRequest>,
    ) -> RpcResult<ListManagedWorktreesResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let workspace = self.record_workspace(&selection, &mut [])?;
        let worktrees = self
            .application
            .list_workspace_managed_worktrees(&workspace, false)
            .map_err(rpc_error)?;
        if request.repair {
            for worktree in &worktrees {
                self.application
                    .repair_managed_worktree(worktree.claim.record_id)
                    .map_err(rpc_error)?;
            }
        }
        Ok(ListManagedWorktreesResponse {
            worktrees: if request.repair {
                Vec::new()
            } else {
                worktrees.into_iter().map(Into::into).collect()
            },
        })
    }
}

#[async_trait]
impl RecordApiServer for Daemon {
    async fn task_stack(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::TaskStackRequest>,
    ) -> RpcResult<Option<forge_app::stacks::TaskStack>> {
        let app = self.record_application(&request.selection, &mut [])?;
        let id = request.record.record_id;
        match request.record.action {
            forge_rpc::TaskStackAction::Show => app.task_stack(id),
            forge_rpc::TaskStackAction::Configure { source } => {
                app.configure_task_stack(id, &source).map(Some)
            }
            forge_rpc::TaskStackAction::Prepare => app.prepare_task_stack(id),
            forge_rpc::TaskStackAction::PublishUnchanged => {
                app.publish_unchanged_task_stack(id, None).map(Some)
            }
            forge_rpc::TaskStackAction::Publish { url } => {
                app.publish_task_stack(id, &url, None).map(Some)
            }
        }
        .map_err(rpc_error)
    }
    async fn project_check_template_show(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::CheckTemplateShowRequest>,
    ) -> RpcResult<forge_rpc::TemplatePage> {
        let mut r = request.record;
        let application =
            self.record_application(&request.selection, std::slice::from_mut(&mut r.project))?;
        application
            .show_check_template(&r.project, r.after, r.limit)
            .map_err(rpc_error)
    }
    async fn project_check_template_set(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::CheckTemplateSetRequest>,
    ) -> RpcResult<forge_rpc::CheckTemplate> {
        let mut r = request.record;
        let application =
            self.record_application(&request.selection, std::slice::from_mut(&mut r.project))?;
        application
            .replace_check_template(&r.project, &r.replacement)
            .map_err(rpc_error)
    }
    async fn record_finding_list(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordFindingListRequest>,
    ) -> RpcResult<forge_rpc::FindingList> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .list_record_findings(r.record, r.after, r.limit, r.compare_revision.as_deref())
            .map_err(rpc_error)
    }
    async fn record_finding_show(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordFindingShowRequest>,
    ) -> RpcResult<forge_rpc::FindingPage> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .show_record_finding(
                r.record,
                r.finding,
                r.after,
                r.limit,
                r.compare_revision.as_deref(),
            )
            .map_err(rpc_error)
    }
    async fn record_finding_raise(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordFindingRaiseRequest>,
    ) -> RpcResult<forge_rpc::Finding> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .raise_record_finding(r.record, &r.finding)
            .map_err(rpc_error)
    }
    async fn record_finding_resolve(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordFindingResolveRequest>,
    ) -> RpcResult<forge_rpc::Finding> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .resolve_record_finding(r.record, r.finding, &r.resolution)
            .map_err(rpc_error)
    }
    async fn record_finding_mutate(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordFindingMutationRequest>,
    ) -> RpcResult<forge_rpc::Finding> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .mutate_record_finding(r.record, r.finding, &r.mutation)
            .map_err(rpc_error)
    }
    async fn record_work_state(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordWorkStateRequest>,
    ) -> RpcResult<forge_app::outcomes::WorkState> {
        self.record_application(&request.selection, &mut [])?
            .record_work_state(request.record.record)
            .map_err(rpc_error)
    }
    async fn record_attempt_begin(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordAttemptBeginRequest>,
    ) -> RpcResult<forge_app::outcomes::Attempt> {
        self.record_application(&request.selection, &mut [])?
            .begin_record_attempt(request.record.record, &request.record.attempt)
            .map_err(rpc_error)
    }
    async fn record_outcome_submit(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordOutcomeSubmitRequest>,
    ) -> RpcResult<forge_app::outcomes::AcceptedOutcome> {
        self.record_application(&request.selection, &mut [])?
            .submit_record_outcome(request.record.record, &request.record.outcome)
            .map_err(rpc_error)
    }
    async fn record_work_invalidate(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordWorkInvalidateRequest>,
    ) -> RpcResult<forge_app::outcomes::WorkState> {
        self.record_application(&request.selection, &mut [])?
            .invalidate_record_work(request.record.record, &request.record.invalidation)
            .map_err(rpc_error)
    }
    async fn record_check_list(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordCheckListRequest>,
    ) -> RpcResult<Vec<forge_app::checks::RecordCheck>> {
        self.record_application(&request.selection, &mut [])?
            .compare_record_checks(
                request.record.record,
                request.record.compare_revision.as_deref(),
            )
            .map_err(rpc_error)
    }
    async fn record_check_show(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordCheckShowRequest>,
    ) -> RpcResult<forge_app::checks::CheckPage> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .compare_record_check(
                r.record,
                r.check,
                r.after,
                r.limit,
                r.compare_revision.as_deref(),
            )
            .map_err(rpc_error)
    }
    async fn record_check_invalidate(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordCheckInvalidateRequest>,
    ) -> RpcResult<forge_app::checks::RecordCheck> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .invalidate_record_check(r.record, r.check, &r.invalidation)
            .map_err(rpc_error)
    }
    async fn record_check_assess(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::RecordCheckAssessRequest>,
    ) -> RpcResult<forge_app::checks::RecordCheck> {
        let application = self.record_application(&request.selection, &mut [])?;
        let r = request.record;
        application
            .assess_record_check(r.record, r.check, &r.assessment)
            .map_err(rpc_error)
    }
    async fn open_initiative(
        &self,
        request: forge_rpc::SelectedRecordRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, &mut request.project_scope.project_slugs)?;
        application
            .open_typed_record_with_generators(
                forge_app::RecordType::Initiative,
                &request.body,
                request.project_scope.project_slugs,
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn ready(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::ReadyRecordsRequest>,
    ) -> RpcResult<forge_rpc::ReadyRecordsResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .ready_records(request.planning, request.include_hitl, request.blocked)
            .map(|records| forge_rpc::ReadyRecordsResponse {
                records: records
                    .into_iter()
                    .map(|item| forge_rpc::ReadyRecordResponse {
                        record: item.record.into(),
                        blocked_by: item.blocked_by,
                        execution_blockers: item.execution_blockers,
                    })
                    .collect(),
            })
            .map_err(rpc_error)
    }

    async fn open(
        &self,
        request: forge_rpc::SelectedRecordRequest<OpenRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<OpenSpecRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, std::slice::from_mut(&mut request.project_slug))?;
        application
            .open_typed_record_with_generators(
                forge_app::RecordType::Spec,
                &request.body,
                vec![request.project_slug],
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task(
        &self,
        request: forge_rpc::SelectedRecordRequest<OpenTaskRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, request.project_slug.as_mut_slice())?;
        application
            .open_typed_record_with_generators(
                forge_app::RecordType::Task,
                &request.body,
                request.project_slug.into_iter().collect(),
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_wayfinder(
        &self,
        request: forge_rpc::SelectedRecordRequest<OpenWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: mut request,
        } = request;
        let application =
            self.record_application(&selection, &mut request.project_scope.project_slugs)?;
        application
            .open_typed_record_with_generators(
                forge_app::RecordType::Wayfinder,
                &request.body,
                request.project_scope.project_slugs,
                request.generated_by_ids,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task_under_spec(
        &self,
        request: forge_rpc::SelectedRecordRequest<OpenTaskUnderSpecRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        application
            .open_task_under_spec_at_template(
                &request.body,
                request.spec_id,
                request.generated_by_ids,
                request.expected_template_version,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn open_task_under_wayfinder(
        &self,
        request: forge_rpc::SelectedRecordRequest<OpenTaskUnderWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<OpenGrillingUnderWayfinderRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        let record = application.show_record(request.id).map_err(rpc_error)?;
        let mut response = RecordResponse::from(record);
        response.forced_completion = application
            .forced_completion(request.id)
            .map_err(rpc_error)?;
        if response.record_type == "task" {
            response.activity = Some(
                application
                    .task_activity(request.id)
                    .map_err(rpc_error)?
                    .into(),
            );
            response.checks = Some(
                application
                    .list_record_checks(request.id)
                    .map_err(rpc_error)?,
            );
        }
        Ok(response)
    }

    async fn list(
        &self,
        request: forge_rpc::SelectedRecordRequest<ListRecordsRequest>,
    ) -> RpcResult<ListRecordsResponse> {
        let forge_rpc::SelectedRecordRequest {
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
                if response.record_type == "task" {
                    response.activity = Some(
                        application
                            .task_activity(response.id)
                            .map_err(rpc_error)?
                            .into(),
                    );
                    response.checks = Some(
                        application
                            .list_record_checks(response.id)
                            .map_err(rpc_error)?,
                    );
                }
                Ok(response)
            })
            .collect::<RpcResult<Vec<_>>>()?;
        Ok(ListRecordsResponse { records })
    }

    async fn edit(
        &self,
        request: forge_rpc::SelectedRecordRequest<EditRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        self.record_application(&selection, &mut [])?
            .edit_record(request.id, &request.body)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn execution_mode_set(
        &self,
        request: forge_rpc::SelectedRecordRequest<forge_rpc::SetExecutionModeRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        // Scope authorization precedes provider/profile access. The record-only
        // composition deliberately has no adapter factory; use the daemon's
        // configured application after this immutable-owner check.
        self.record_application(&selection, &mut [])?
            .show_record(request.id)
            .map_err(rpc_error)?;
        self.application
            .set_record_execution_mode(
                request.id,
                request.expected,
                request.mode,
                &request.actor,
                &request.message,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn start(
        &self,
        request: forge_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<DoneRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
            selection,
            record: request,
        } = request;
        let application = self.record_application(&selection, &mut [])?;
        let (record, already_done, dependency_consequences) = if request.force {
            let result = application
                .force_done_record(
                    request.id,
                    request.completion_resolution.as_deref(),
                    "operator",
                )
                .map_err(rpc_error)?;
            (
                result.record,
                result.already_done,
                result.dependency_consequences,
            )
        } else {
            (
                application
                    .done_record(request.id, request.completion_resolution.as_deref())
                    .map_err(rpc_error)?,
                false,
                None,
            )
        };
        let mut response = RecordResponse::from(record);
        response.already_done = already_done;
        response.dependency_consequences = dependency_consequences;
        response.forced_completion = application
            .forced_completion(request.id)
            .map_err(rpc_error)?;
        Ok(response)
    }

    async fn relate(
        &self,
        request: forge_rpc::SelectedRecordRequest<RelateRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<RelateRecordRequest>,
    ) -> RpcResult<RecordResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ListRecordUpdatesResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<AddRecordCommentRequest>,
    ) -> RpcResult<forge_rpc::RecordCommentResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<RecordIdRequest>,
    ) -> RpcResult<ListRecordCommentsResponse> {
        let forge_rpc::SelectedRecordRequest {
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
        request: forge_rpc::SelectedRecordRequest<DeleteRecordCommentRequest>,
    ) -> RpcResult<()> {
        let forge_rpc::SelectedRecordRequest {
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
        selection: &forge_rpc::RecordSelection,
        projects: &mut [String],
    ) -> RpcResult<forge_app::Application> {
        let workspace = self.record_workspace(selection, projects)?;
        self.application
            .records_in_workspace(&workspace)
            .map_err(rpc_error)
    }

    fn record_workspace(
        &self,
        selection: &forge_rpc::RecordSelection,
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
            let reference = forge_app::ProjectReference::parse(project).map_err(rpc_error)?;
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

fn relationship_kind(kind: &str) -> RpcResult<forge_app::RecordRelationshipKind> {
    match kind {
        "child-of" => Ok(forge_app::RecordRelationshipKind::ParentChild),
        "waits-for" => Ok(forge_app::RecordRelationshipKind::WaitsFor),
        "builds-on" => Ok(forge_app::RecordRelationshipKind::BuildsOn),
        "depends-on" | "ordering-only-depends-on" => Err(rpc_error(RegistrationError::new(
            "unsupported-relationship-kind",
            "Legacy prerequisite declarations are no longer supported; use waits-for for completion only or builds-on for completion and verified repository inheritance",
        ))),
        "generated-by" => Ok(forge_app::RecordRelationshipKind::GeneratedBy),
        "initiative" => Ok(forge_app::RecordRelationshipKind::Initiative),
        _ => Err(rpc_error(RegistrationError::new(
            "unsupported-relationship-kind",
            "Relationship kind must be child-of, waits-for, builds-on, generated-by, or initiative",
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
        .merge(forge_rpc::WorkspaceApiServer::into_rpc(daemon.clone()))
        .expect("Workspace RPC methods are unique");
    methods
        .merge(ProjectApiServer::into_rpc(daemon.clone()))
        .expect("RPC method names must not overlap");
    methods
        .merge(forge_rpc::AssignmentApiServer::into_rpc(daemon.clone()))
        .expect("Assignment RPC method names are unique");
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
    let mut daemon = Daemon::with_daemon_instance_id(application, daemon_instance_id);
    let store_root = config.store_path.parent().unwrap_or_else(|| Path::new("."));
    daemon.capability_secret_root = Some(
        if store_root.is_absolute() {
            store_root.to_owned()
        } else {
            env::current_dir()?.join(store_root)
        }
        .join("assignment-capabilities"),
    );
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
    mod stack_tests {
        include!("stack_tests.rs");
    }
    mod unchanged_checkout_tests {
        include!("unchanged_checkout_tests.rs");
    }
    mod check_tests {
        include!("check_tests.rs");
    }
    include!("assignment_actions_tests.rs");
    include!("assignment_finding_tests.rs");
    include!("assignment_finding_security_tests.rs");
    use std::{
        net::{IpAddr, Ipv4Addr, SocketAddr},
        path::{Path, PathBuf},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    #[cfg(unix)]
    use tokio::io::AsyncWriteExt;

    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
    };
    use forge_app::{
        AgentDispatchRepository, Application, NewAgentAssignment, NewTypedRecord, Project,
        RecordRelationshipKind, RecordRepository, RecordType, RegistrationError,
        RepositoryInspector,
    };
    use forge_rpc::{
        DoneRecordRequest, EditRecordRequest, ListRecordsRequest,
        OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
        OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
        ProjectApiClient, ProjectHereRequest, ProjectScopeRequest, RecordApiClient,
        RecordIdRequest, RegisterProjectRequest, SystemApiClient, SystemApiServer,
    };
    use forge_store::SqliteProjectRepository;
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

        fn head_commit(&self, _: &Path) -> Result<String, RegistrationError> {
            Ok("test-base".into())
        }
    }

    #[test]
    fn recovery_validates_repository_branch_path_and_base() {
        use forge_app::ManagedWorktreeAdapter;
        let root = std::env::temp_dir().join(format!(
            "forge-recovery-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let repo = root.join("repo");
        let tree = root.join("tree");
        std::fs::create_dir_all(&repo).unwrap();
        super::git(&repo, &["init"]).unwrap();
        super::git(
            &repo,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-m",
                "base",
            ],
        )
        .unwrap();
        let base = super::git(&repo, &["rev-parse", "HEAD"]).unwrap();
        super::git(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                "feat/forge-2",
                tree.to_str().unwrap(),
                &base,
            ],
        )
        .unwrap();
        let adapter = super::GitWorktreeAdapter;
        adapter
            .validate_recovery(&repo, &tree, "feat/forge-2", &base)
            .unwrap();
        assert!(
            adapter
                .validate_recovery(&repo, &tree, "wrong", &base)
                .is_err()
        );
        assert!(
            adapter
                .validate_recovery(&repo, &tree, "feat/forge-2", "bad-base")
                .is_err()
        );
        assert!(
            adapter
                .validate_recovery(&repo, &tree.join("missing"), "feat/forge-2", &base)
                .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn git_worktree_safety_reports_missing_and_invalid_checkouts() {
        use forge_app::ManagedWorktreeAdapter;

        let adapter = super::GitWorktreeAdapter;
        let missing = adapter.assess(Path::new("/definitely-not-a-forge-worktree"));
        assert_eq!(missing.facts, ["checkout-missing"]);
        assert_eq!(missing.blockers, ["checkout-missing"]);
        assert!(!missing.removable);

        let directory = std::env::temp_dir().join(format!(
            "forge-invalid-worktree-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let invalid = adapter.assess(&directory);
        assert_eq!(invalid.facts, ["git-metadata-invalid"]);
        assert_eq!(invalid.blockers, ["git-metadata-invalid"]);
        adapter.remove(&directory, true).unwrap();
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
        forge_app::WorkspaceRepository::create_workspace(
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

    struct AssignmentTestDaemon {
        daemon: Daemon,
        database_path: PathBuf,
    }

    impl AssignmentTestDaemon {
        fn daemon(&self) -> Daemon {
            self.daemon.clone()
        }
    }

    impl Drop for AssignmentTestDaemon {
        fn drop(&mut self) {
            let daemon = std::mem::replace(&mut self.daemon, Daemon::new(test_application()));
            drop(daemon);
            let _ =
                std::fs::remove_dir_all(self.database_path.with_extension("assignment-secrets"));
            let _ = std::fs::remove_dir_all(self.database_path.with_extension("owner-root"));
            let _ = std::fs::remove_file(&self.database_path);
        }
    }

    fn assignment_test_daemon() -> (AssignmentTestDaemon, String, u64) {
        assignment_test_daemon_scoped(false)
    }

    fn assignment_test_daemon_scoped(scoped: bool) -> (AssignmentTestDaemon, String, u64) {
        let database_path = std::env::temp_dir().join(format!(
            "forge-assignment-endpoint-{}-{}.sqlite3",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = SqliteProjectRepository::open(&database_path).unwrap();
        store.insert_legacy_agent_profiles().unwrap();
        if scoped {
            let root = database_path.with_extension("owner-root");
            std::fs::create_dir_all(&root).unwrap();
            forge_app::WorkspaceRepository::create_workspace(&store, "test", "Test", &root)
                .unwrap();
            super::test_projects::register(&store, "alpha", Some(&root.join("alpha")));
        } else {
            super::test_projects::register(&store, "alpha", None);
        }
        let owner = store
            .open_typed_record(&NewTypedRecord {
                record_type: RecordType::Task,
                body: "owner".into(),
                project_slugs: vec!["alpha".into()],
                generated_by_ids: vec![],
            })
            .unwrap();
        let target = store
            .open_typed_record(&NewTypedRecord {
                record_type: RecordType::Task,
                body: "target".into(),
                project_slugs: vec!["alpha".into()],
                generated_by_ids: vec![],
            })
            .unwrap();
        // Historical Assignment fixtures retain accepted evidence seeded through the
        // public Manual boundary before ownership is claimed; no live agents run.
        store.edit_record(target.id, "updated target").unwrap();
        for record in [owner.id, target.id] {
            check_tests::pass_checks(&store, record);
            store.reopen_record(record).unwrap();
        }
        store
            .relate_records(owner.id, target.id, RecordRelationshipKind::DependsOn)
            .unwrap();
        store
            .create_agent_assignment(&NewAgentAssignment {
                id: "owner-assignment".into(),
                record_id: owner.id,
                project_slug: "alpha".into(),
                profile_revision: 1,
            })
            .unwrap();
        store
            .create_agent_assignment(&NewAgentAssignment {
                id: "target-assignment".into(),
                record_id: target.id,
                project_slug: "alpha".into(),
                profile_revision: 1,
            })
            .unwrap();
        drop(store);
        let records = SqliteProjectRepository::open(&database_path).unwrap();
        let dispatch = SqliteProjectRepository::open(&database_path).unwrap();
        let root = database_path.with_extension("assignment-secrets");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("owner-assignment"), "assignment-test-secret").unwrap();
        (
            AssignmentTestDaemon {
                daemon: {
                    let mut daemon = Daemon::new(Application::with_assignments(
                        Box::new(records),
                        Box::new(dispatch),
                        Box::new(TestInspector),
                    ));
                    daemon.capability_secret_root = Some(root);
                    daemon
                },
                database_path,
            },
            "owner-assignment".into(),
            target.id,
        )
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn assignment_checks_are_bound_and_attributed() {
        use forge_rpc::{
            AssignmentApiServer, AssignmentCheckAssessRequest, AssignmentCheckListRequest,
        };
        let (fixture, assignment, _) = assignment_test_daemon();
        let root = fixture.database_path.with_extension("check-secrets");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(&assignment), "check-secret\n").unwrap();
        let mut daemon = fixture.daemon();
        daemon.capability_secret_root = Some(root.clone());
        let checks = AssignmentApiServer::check_list(
            &daemon,
            AssignmentCheckListRequest {
                assignment_id: assignment.clone(),
                secret: "check-secret".into(),
                compare_revision: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(checks[0].name, "Implementation");
        let rejected = AssignmentApiServer::check_assess(
            &daemon,
            AssignmentCheckAssessRequest {
                assignment_id: assignment.clone(),
                secret: "check-secret".into(),
                check: checks[0].id,
                expected_version: checks[0].version,
                verdict: forge_app::checks::Verdict::Pass,
                message: "deliverables verified".into(),
                revision: None,
                dirty: Some(false),
            },
        )
        .await
        .unwrap_err();
        assert!(rejected.to_string().contains("attempt-required"));
        let session = daemon
            .assignment_session(&assignment, "check-secret")
            .unwrap();
        let store = SqliteProjectRepository::open(&fixture.database_path).unwrap();
        let task = store.agent_assignment(&assignment).unwrap().record_id;
        let check = checks[0].id;
        let input = forge_app::checks::AssessmentInput {
            actor: "forged operator".into(),
            expected_version: checks[0].version,
            verdict: forge_app::checks::Verdict::Fail,
            message: "needs work".into(),
            revision: Some("a".repeat(40)),
            dirty: Some(true),
        };
        let before = store.list_record_updates(task).unwrap();
        assert_eq!(
            session.check_assess(check, &input).unwrap_err().code,
            "attempt-required"
        );
        assert_eq!(store.list_record_updates(task).unwrap(), before);
        let invalidation = forge_app::checks::InvalidationInput {
            actor: "untrusted".into(),
            expected_version: checks[0].version,
            assessment_id: checks[0].latest_assessment.as_ref().unwrap().id,
            message: "withdraw evidence".into(),
            revision: Some("b".repeat(40)),
            dirty: None,
        };
        let pending = AssignmentApiServer::check_invalidate(
            &daemon,
            forge_rpc::AssignmentCheckInvalidateRequest {
                assignment_id: assignment.clone(),
                secret: "check-secret".into(),
                check,
                expected_version: invalidation.expected_version,
                assessment_id: invalidation.assessment_id,
                message: invalidation.message.clone(),
                revision: invalidation.revision.clone(),
                dirty: invalidation.dirty,
            },
        )
        .await
        .unwrap();
        assert_eq!(pending.current_verdict, None);
        let i = pending
            .latest_assessment
            .as_ref()
            .unwrap()
            .invalidation
            .as_ref()
            .unwrap();
        assert_eq!(i.actor, assignment);
        assert_eq!(i.assignment_id.as_deref(), Some(assignment.as_str()));
        let mut repeated = invalidation.clone();
        repeated.expected_version = pending.version;
        assert_eq!(
            session.check_invalidate(check, &repeated).unwrap_err().code,
            "invalid-transition"
        );
        repeated.assessment_id = checks[0].latest_assessment.as_ref().unwrap().id;
        assert_eq!(
            session.check_invalidate(check, &repeated).unwrap_err().code,
            "invalid-transition"
        );
        let page = session
            .check_show(check, None, 1, Some(&"a".repeat(40)))
            .unwrap();
        assert_eq!(page.activities.len(), 1);
        assert_eq!(
            page.check.latest_assessment.as_ref().unwrap().comparison,
            forge_app::checks::RevisionComparison::Unknown
        );
        assert_eq!(
            page.check
                .latest_assessment
                .as_ref()
                .unwrap()
                .invalidation
                .as_ref()
                .unwrap()
                .comparison,
            forge_app::checks::RevisionComparison::Mismatching
        );
        let next = session
            .check_show(check, page.next_cursor, 1, None)
            .unwrap();
        assert!(next.activities[0].id > page.activities[0].id);
        assert_eq!(
            session.check_show(check, None, 101, None).unwrap_err().code,
            "invalid-page"
        );
        // A related Task may be read through the existing context API, but its Checks
        // cannot be substituted into own-Task operations.
        let other = store
            .agent_assignment("target-assignment")
            .unwrap()
            .record_id;
        let foreign = store.list_record_checks(other).unwrap()[0].id;
        assert!(session.record(other).is_ok());
        assert_eq!(
            session
                .check_show(foreign, None, 10, None)
                .unwrap_err()
                .code,
            "check-not-found"
        );
        let mut fresh = input.clone();
        fresh.expected_version = pending.version;
        assert_eq!(
            session.check_assess(foreign, &fresh).unwrap_err().code,
            "check-not-found"
        );
        assert!(
            daemon
                .assignment_session(&assignment, "wrong-secret")
                .is_err()
        );
        std::fs::remove_file(root.join(&assignment)).unwrap();
        assert_eq!(
            session.check_list(None).unwrap_err().code,
            "assignment-capability-denied"
        );
        std::fs::write(root.join(&assignment), "check-secret\n").unwrap();
        // Satisfy existing lifecycle/dependency constraints before comparing Check gates.
        check_tests::pass_checks(&store, other);
        store
            .start_owned_record(other, "target-assignment")
            .unwrap();
        store
            .close_agent_assignment(
                "target-assignment",
                forge_app::AgentAssignmentClosureReason::Retired,
            )
            .unwrap();
        store.done_record(other, None).unwrap();
        session.acknowledge().unwrap();
        session.start().unwrap();
        // Pending completion reports exactly the repository's shared blockers.
        let operator_error = store.done_record(task, None).unwrap_err();
        let assignment_error = session.done(None, None).unwrap_err();
        assert_eq!(operator_error, assignment_error);
        assert!(operator_error.message.contains(&check.to_string()));
        fresh.verdict = forge_app::checks::Verdict::Pass;
        assert_eq!(
            session.check_assess(check, &fresh).unwrap_err().code,
            "attempt-required"
        );
        assert_eq!(store.record_work_state(task).unwrap().generation, 2);
        store
            .close_agent_assignment(
                &assignment,
                forge_app::AgentAssignmentClosureReason::Retired,
            )
            .unwrap();
        assert_eq!(
            session.check_list(None).unwrap_err().code,
            "assignment-capability-denied"
        );
        assert_eq!(
            session.check_assess(check, &fresh).unwrap_err().code,
            "assignment-capability-denied"
        );
        let reopened = SqliteProjectRepository::open(&fixture.database_path).unwrap();
        let persisted = reopened.show_record_check(task, check, None, 10).unwrap();
        assert!(
            persisted
                .assessments
                .iter()
                .all(|a| a.assignment_id.is_none() && !a.attempt_id.is_empty())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn assignment_template_checks_share_gates_and_reject_foreign_scope() {
        use forge_app::check_templates::{CheckCriterion, TemplateReplacement};
        let (fixture, _, _) = assignment_test_daemon_scoped(true);
        let store = SqliteProjectRepository::open(&fixture.database_path).unwrap();
        store
            .replace_check_template(
                "alpha",
                &TemplateReplacement {
                    expected_version: 0,
                    actor: "operator".into(),
                    message: "require review".into(),
                    criteria: [
                        forge_app::check_templates::baseline(),
                        vec![CheckCriterion {
                            name: "Review".into(),
                            description: "Review deliverables".into(),
                            profile_revision: None,
                        }],
                    ]
                    .concat(),
                },
            )
            .unwrap();
        let task = store
            .open_typed_record(&NewTypedRecord {
                record_type: RecordType::Task,
                body: "templated".into(),
                project_slugs: vec!["alpha".into()],
                generated_by_ids: vec![],
            })
            .unwrap();
        let task = store
            .set_stored_execution_mode(task.id, forge_app::ExecutionMode::Dispatched)
            .unwrap();
        store
            .create_agent_assignment(&NewAgentAssignment {
                id: "templated".into(),
                record_id: task.id,
                project_slug: "alpha".into(),
                profile_revision: 1,
            })
            .unwrap();
        let root = fixture.database_path.with_extension("template-secrets");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("templated"), "secret").unwrap();
        let mut daemon = fixture.daemon();
        daemon.capability_secret_root = Some(root.clone());
        let session = daemon.assignment_session("templated", "secret").unwrap();
        session.acknowledge().unwrap();
        session.start().unwrap();
        let checks = session.check_list(None).unwrap();
        assert_eq!(
            checks.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["Implementation", "Review"]
        );
        let error = session.done(None, None).unwrap_err();
        assert_eq!(error, store.done_record(task.id, None).unwrap_err());
        assert_eq!(error.code, "dispatched-completion-forbidden");
        let input = forge_app::checks::AssessmentInput {
            actor: "ignored".into(),
            expected_version: 1,
            verdict: forge_app::checks::Verdict::Pass,
            message: "verified".into(),
            revision: None,
            dirty: None,
        };
        let mut invalid = input.clone();
        invalid.message = " ".into();
        let updates = store.list_record_updates(task.id).unwrap();
        assert_eq!(
            session
                .check_assess(checks[0].id, &invalid)
                .unwrap_err()
                .code,
            "invalid-assessment"
        );
        invalid.message = "ok".into();
        invalid.revision = Some("short".into());
        assert_eq!(
            session
                .check_assess(checks[0].id, &invalid)
                .unwrap_err()
                .code,
            "invalid-revision"
        );
        assert_eq!(store.list_record_updates(task.id).unwrap(), updates);
        assert_eq!(
            session.check_assess(checks[0].id, &input).unwrap_err().code,
            "attempt-required"
        );
        assert!(session.done(None, None).is_err());
        // Cross-Workspace Check IDs do not acquire authority through capability requests.
        forge_app::WorkspaceRepository::create_workspace(&store, "foreign", "Foreign", &root)
            .unwrap();
        let foreign_store = store.records_in_workspace("foreign").unwrap();
        let foreign = foreign_store
            .open_typed_record(&NewTypedRecord {
                record_type: RecordType::Task,
                body: "foreign".into(),
                project_slugs: vec![],
                generated_by_ids: vec![],
            })
            .unwrap();
        let foreign_check = foreign_store
            .list_record_checks(foreign.id)
            .unwrap()
            .remove(0);
        assert!(session.record(foreign.id).is_err());
        assert_eq!(
            session
                .check_assess(foreign_check.id, &input)
                .unwrap_err()
                .code,
            "check-not-found"
        );
        assert_eq!(
            session
                .check_show(foreign_check.id, None, 1, None)
                .unwrap_err()
                .code,
            "check-not-found"
        );
        assert_eq!(
            session.check_assess(checks[1].id, &input).unwrap_err().code,
            "attempt-required"
        );
        assert_eq!(
            session.done(None, None).unwrap_err().code,
            "dispatched-completion-forbidden"
        );
        let grilling = store
            .open_typed_record(&NewTypedRecord {
                record_type: RecordType::Grilling,
                body: "decision".into(),
                project_slugs: vec!["alpha".into()],
                generated_by_ids: vec![],
            })
            .unwrap();
        store
            .create_agent_assignment(&NewAgentAssignment {
                id: "grilling-checks".into(),
                record_id: grilling.id,
                project_slug: "alpha".into(),
                profile_revision: 1,
            })
            .unwrap();
        std::fs::write(root.join("grilling-checks"), "secret").unwrap();
        let grilling_session = daemon
            .assignment_session("grilling-checks", "secret")
            .unwrap();
        assert_eq!(
            grilling_session.check_list(None).unwrap_err().code,
            "invalid-record-type"
        );
        assert_eq!(
            grilling_session
                .check_assess(checks[0].id, &input)
                .unwrap_err()
                .code,
            "invalid-record-type"
        );
        // Operator attribution remains explicitly distinct, even if it uses the same actor text.
        check_tests::pass_checks(foreign_store.as_ref(), foreign.id);
        let assessment = foreign_store.list_record_checks(foreign.id).unwrap()[0]
            .latest_assessment
            .clone()
            .unwrap();
        assert_eq!(assessment.assignment_id, None);
        assert!(!assessment.attempt_id.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn assignment_check_wire_rejects_caller_identity_and_task_selection() {
        let base = serde_json::json!({"assignmentId":"a", "secret":"s", "check":1,
            "expectedVersion":1, "verdict":"pass", "message":"verified"});
        for field in ["actor", "task", "target", "assignment_id", "criteria"] {
            let mut request = base.clone();
            request[field] = serde_json::json!("injected");
            assert!(
                serde_json::from_value::<forge_rpc::AssignmentCheckAssessRequest>(request).is_err()
            );
        }
        let mut request = base;
        request.as_object_mut().unwrap().remove("expectedVersion");
        assert!(
            serde_json::from_value::<forge_rpc::AssignmentCheckAssessRequest>(request).is_err()
        );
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
        let later_owner = StoreOwnershipLock::acquire(&store_path).unwrap();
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
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let bind_addr = probe.local_addr().unwrap();
        drop(probe);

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
                .contains("exclusive daemon ownership lock")
        );
        let listener = std::net::TcpListener::bind(bind_addr)
            .expect("rejected daemon must not bind its listener");
        drop(listener);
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
            forge_rpc::RevisionIdentity::from(forge_build_info::current())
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
        fn selected<T>(record: T) -> forge_rpc::SelectedRecordRequest<T> {
            forge_rpc::SelectedRecordRequest::selected("test", record)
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
        let folder = std::fs::canonicalize(format!("{}/../..", env!("CARGO_MANIFEST_DIR")))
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
                expected_template_version: None,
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
                    expected_template_version: None,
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
                force: false,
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
