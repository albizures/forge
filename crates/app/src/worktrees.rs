//! Managed Worktrees and Project Setup Hooks: checkouts Forge creates, tracks and removes
//! only on an explicit command. They never refuse a Task's start or completion.
use super::{Application, Record, RecordRepository, RecordStatus, RecordType, RegistrationError};
use std::path::{Path, PathBuf};

/// Durable state of a Worktree Claim.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorktreeClaimState {
    Reserving,
    Active,
    CleanupRequired,
}

/// Forge's exclusive durable association of one Record with a Managed Worktree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorktreeClaim {
    pub record_id: u64,
    pub project_slug: String,
    pub path: PathBuf,
    pub state: WorktreeClaimState,
}

/// Whether a Record may have a Managed Worktree created or adopted: an Open or In Progress
/// Task with exactly one Project.
#[must_use]
pub fn is_worktree_eligible(record: &Record) -> bool {
    record.record_type == RecordType::Task
        && record.status != RecordStatus::Done
        && record.project_slugs.len() == 1
}

/// The branch a Task's checkout uses when none is given.
#[must_use]
pub fn default_task_branch(record_id: u64) -> String {
    format!("feat/forge-{record_id}")
}

/// Derives the only path Forge may use for a Record's Managed Worktree.
#[must_use]
pub fn managed_worktree_path(root: &Path, project_slug: &str, record_id: u64) -> PathBuf {
    root.join(".forge/worktrees")
        .join(project_slug)
        .join(record_id.to_string())
}

/// Validates the fixed placement against canonical existing ancestors before Git or filesystem
/// effects. Symlink redirection (including dangling links) is never used for managed checkouts.
///
/// # Errors
/// Returns an actionable error for missing Workspace roots or redirected path components.
pub fn validate_managed_worktree_placement(path: &Path) -> Result<(), RegistrationError> {
    let invalid = || {
        RegistrationError::new(
            "managed-worktree-path-invalid",
            "Managed Worktree placement is missing or redirected by a symlink; restore the fixed Workspace path before retrying",
        )
    };
    let root = path.ancestors().nth(4).ok_or_else(invalid)?;
    if std::fs::canonicalize(root).map_err(|_| invalid())? != root {
        return Err(invalid());
    }
    for ancestor in path.ancestors().take(4) {
        match std::fs::symlink_metadata(ancestor) {
            Ok(_) => {
                if std::fs::canonicalize(ancestor).map_err(|_| invalid())? != ancestor {
                    return Err(invalid());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(invalid()),
        }
    }
    Ok(())
}

/// Persistence boundary for managed-worktree configuration and claims.
#[allow(clippy::missing_errors_doc)]
pub trait ManagedWorktreeRepository: RecordRepository {
    /// Returns the fixed Workspace-rooted placement for a single-Project Task.
    fn worktree_path(&self, record_id: u64) -> Result<PathBuf, RegistrationError>;
    /// Sets or clears a Project Setup Hook.
    fn set_project_setup_hook(
        &self,
        project_slug: &str,
        hook: Option<&str>,
    ) -> Result<(), RegistrationError>;
    /// Returns a Project's Setup Hook.
    fn project_setup_hook(&self, project_slug: &str) -> Result<Option<String>, RegistrationError>;
    /// Atomically claims a validated, unclaimed checkout at the fixed path.
    fn recover_worktree_claim(
        &self,
        record_id: u64,
        path: &Path,
    ) -> Result<WorktreeClaim, RegistrationError>;
    /// Atomically reserves the sole Claim for an eligible Record, or returns its Claim.
    fn reserve_worktree_claim(&self, record_id: u64) -> Result<WorktreeClaim, RegistrationError>;
    /// Marks a Claim active once its checkout exists and its hook has run.
    fn activate_worktree_claim(&self, record_id: u64) -> Result<WorktreeClaim, RegistrationError>;
    /// Marks a Claim whose creation failed, keeping whatever it made.
    fn require_worktree_claim_cleanup(
        &self,
        record_id: u64,
    ) -> Result<WorktreeClaim, RegistrationError>;
    /// Returns one Claim, including Claims retained after Record completion.
    fn worktree_claim(&self, record_id: u64) -> Result<Option<WorktreeClaim>, RegistrationError>;
    /// Lists all Claims, including Claims retained after Record completion.
    fn worktree_claims(&self) -> Result<Vec<WorktreeClaim>, RegistrationError>;
    /// Deletes a Claim once its checkout is gone.
    fn delete_worktree_claim(&self, record_id: u64) -> Result<(), RegistrationError>;
}

/// One local fact about a Managed Worktree that bears on its removal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorktreeSafetyFact {
    /// Nothing is at the path; nothing can be lost.
    CheckoutMissing,
    /// The path is not a valid Git checkout rooted there, so its state is unknown.
    GitMetadataInvalid,
    /// The Claim's path is not the fixed path, or a symlink redirects it.
    PlacementInvalid,
    Clean,
    Dirty,
    HeadInRemoteBranch,
    HeadNotInRemoteBranch,
    /// Git could not say whether HEAD is in a remote-tracking branch.
    HeadContainmentUnknown,
    /// The Task is In Progress; its checkout is work in use.
    TaskInProgress,
}

impl WorktreeSafetyFact {
    /// The fact's stable wire name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CheckoutMissing => "checkout-missing",
            Self::GitMetadataInvalid => "git-metadata-invalid",
            Self::PlacementInvalid => "placement-invalid",
            Self::Clean => "clean",
            Self::Dirty => "dirty",
            Self::HeadInRemoteBranch => "head-in-remote-branch",
            Self::HeadNotInRemoteBranch => "head-not-in-remote-branch",
            Self::HeadContainmentUnknown => "head-containment-unknown",
            Self::TaskInProgress => "task-in-progress",
        }
    }

    /// Whether the fact refuses ordinary removal: possible lost work, or an unknown.
    #[must_use]
    pub fn blocks_removal(self) -> bool {
        !matches!(
            self,
            Self::CheckoutMissing | Self::Clean | Self::HeadInRemoteBranch
        )
    }
}

/// Local, offline evidence supporting a Managed Worktree removal decision.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorktreeSafetyAssessment {
    pub facts: Vec<WorktreeSafetyFact>,
}

impl WorktreeSafetyAssessment {
    /// Whether the assessment found `fact`.
    #[must_use]
    pub fn has(&self, fact: WorktreeSafetyFact) -> bool {
        self.facts.contains(&fact)
    }

    /// The facts that refuse ordinary removal, in order.
    #[must_use]
    pub fn blockers(&self) -> Vec<WorktreeSafetyFact> {
        self.facts
            .iter()
            .copied()
            .filter(|fact| fact.blocks_removal())
            .collect()
    }

    /// Whether ordinary removal may proceed.
    #[must_use]
    pub fn removable(&self) -> bool {
        self.blockers().is_empty()
    }

    /// Whether the checkout is missing or not a valid Git checkout.
    #[must_use]
    pub fn checkout_invalid(&self) -> bool {
        self.facts.iter().any(|fact| {
            matches!(
                fact,
                WorktreeSafetyFact::CheckoutMissing
                    | WorktreeSafetyFact::GitMetadataInvalid
                    | WorktreeSafetyFact::PlacementInvalid
            )
        })
    }

    fn blockers_text(&self) -> String {
        self.blockers()
            .iter()
            .map(|fact| fact.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Server-owned Git and platform-shell operations for Managed Worktrees. None of them
/// fetches, pushes or talks to any remote.
#[allow(clippy::missing_errors_doc)]
pub trait ManagedWorktreeAdapter: Send + Sync {
    /// Whether `branch` is a local branch of `repository`.
    fn branch_exists(&self, repository: &Path, branch: &str) -> Result<bool, RegistrationError>;
    /// Checks out `branch` at `path`: an existing branch as it is, or a new one from `base`.
    /// A failure carries Git's own text.
    fn create(
        &self,
        repository: &Path,
        path: &Path,
        branch: &str,
        base: Option<&str>,
    ) -> Result<(), RegistrationError>;
    /// Clears what a failed creation left at `path` so it can start again: the directory,
    /// deleted raw, and Git's registration of it. A locked worktree is refused, untouched.
    fn clear_leftover(&self, repository: &Path, path: &Path) -> Result<(), RegistrationError>;
    /// Accepts `path` only if it is a checkout of `repository` rooted exactly there.
    fn validate_recovery(&self, repository: &Path, path: &Path) -> Result<(), RegistrationError>;
    /// Removes the checkout at `path` through Git, deleting no branch. With `force`, a dirty
    /// checkout is removed too, and a directory whose Git metadata is invalid is deleted raw.
    /// A locked worktree is never removed.
    fn remove(&self, repository: &Path, path: &Path, force: bool) -> Result<(), RegistrationError>;
    /// Local facts: whether the checkout exists and is valid, clean, and has its HEAD in a
    /// remote-tracking branch.
    fn assess(&self, path: &Path) -> WorktreeSafetyAssessment;
    /// Runs a Project Setup Hook in `path`, without a timeout. A failure carries the end of
    /// the hook's output.
    fn run_setup_hook(
        &self,
        path: &Path,
        hook: &str,
        project_slug: &str,
        record_id: u64,
        branch: &str,
        base: Option<&str>,
    ) -> Result<(), RegistrationError>;
}

/// A Claim, its Record's status and its current local removal assessment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedWorktreeInfo {
    pub claim: WorktreeClaim,
    pub record_status: RecordStatus,
    pub safety: WorktreeSafetyAssessment,
}

/// What `doctor` finds in a Workspace: Claims that are not active or whose checkout is
/// missing or invalid, and directories at the fixed layout that no Claim owns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorktreeDoctorReport {
    pub problems: Vec<ManagedWorktreeInfo>,
    pub unclaimed: Vec<PathBuf>,
}

impl Application {
    fn managed_worktrees(&self) -> Result<&dyn ManagedWorktreeRepository, RegistrationError> {
        self.managed_worktrees.as_deref().ok_or_else(|| {
            RegistrationError::new(
                "managed-worktrees-unavailable",
                "Managed Worktrees are not configured for this daemon",
            )
        })
    }

    fn worktree_adapter(&self) -> Result<&dyn ManagedWorktreeAdapter, RegistrationError> {
        self.worktree_adapter.as_deref().ok_or_else(|| {
            RegistrationError::new(
                "managed-worktrees-unavailable",
                "Managed Worktree Git operations are not configured for this daemon",
            )
        })
    }

    fn eligible_task(&self, record_id: u64) -> Result<Record, RegistrationError> {
        let record = self.managed_worktrees()?.show_record(record_id)?;
        if is_worktree_eligible(&record) {
            Ok(record)
        } else if record.status == RecordStatus::Done {
            Err(RegistrationError::new(
                "task-done",
                "a Done Task cannot have a Managed Worktree created or adopted",
            ))
        } else {
            Err(RegistrationError::new(
                "worktree-ineligible-record",
                "a Managed Worktree requires a Task scoped to exactly one Project",
            ))
        }
    }

    /// Creates a Task's Managed Worktree and runs its Project's Setup Hook there.
    ///
    /// `branch` defaults to `feat/forge-<id>`. An existing branch is checked out without
    /// `base`; a new one needs `base`. Running it again retries a failed creation: with a
    /// valid checkout it reruns the hook there and deletes nothing, without one it starts
    /// again. Forge stores neither the branch nor the base.
    ///
    /// # Errors
    ///
    /// Returns eligibility, branch, Git or hook failures; Git's text and the end of the
    /// hook's output are in the message.
    pub fn create_managed_worktree(
        &self,
        record_id: u64,
        branch: Option<&str>,
        base: Option<&str>,
    ) -> Result<WorktreeClaim, RegistrationError> {
        let managed = self.managed_worktrees()?;
        let adapter = self.worktree_adapter()?;
        let record = self.eligible_task(record_id)?;
        let branch = branch.map_or_else(|| default_task_branch(record_id), str::to_owned);
        let path = managed.worktree_path(record_id)?;
        validate_managed_worktree_placement(&path)?;
        let project = managed.project(&record.project_slugs[0])?;
        if let Some(claim) = managed.worktree_claim(record_id)? {
            let valid = !adapter.assess(&claim.path).checkout_invalid();
            match claim.state {
                WorktreeClaimState::Active if valid => return Ok(claim),
                WorktreeClaimState::Active => {
                    return Err(RegistrationError::new(
                        "managed-worktree-invalid",
                        "the Task's Managed Worktree is missing or invalid; remove it with `forge worktree remove --force` and create it again",
                    ));
                }
                WorktreeClaimState::Reserving | WorktreeClaimState::CleanupRequired if valid => {
                    return self.finish_worktree(&claim, &branch, base);
                }
                WorktreeClaimState::Reserving | WorktreeClaimState::CleanupRequired => {
                    adapter.clear_leftover(&project.project_root, &claim.path)?;
                }
            }
        }
        match (adapter.branch_exists(&project.project_root, &branch)?, base) {
            (true, Some(_)) => {
                return Err(RegistrationError::new(
                    "branch-exists",
                    format!("branch `{branch}` exists and is checked out as it is; drop --base"),
                ));
            }
            (false, None) => {
                return Err(RegistrationError::new(
                    "base-required",
                    format!("branch `{branch}` does not exist; give --base to start it from"),
                ));
            }
            _ => {}
        }
        let claim = managed.reserve_worktree_claim(record_id)?;
        if let Err(error) = adapter.create(&project.project_root, &claim.path, &branch, base) {
            return Err(mark_for_cleanup(managed, record_id, error));
        }
        self.finish_worktree(&claim, &branch, base)
    }

    /// Runs the hook in a valid checkout and activates its Claim. A failure keeps the
    /// checkout and marks the Claim, so `create` again retries.
    fn finish_worktree(
        &self,
        claim: &WorktreeClaim,
        branch: &str,
        base: Option<&str>,
    ) -> Result<WorktreeClaim, RegistrationError> {
        let managed = self.managed_worktrees()?;
        let adapter = self.worktree_adapter()?;
        let hook = managed.project_setup_hook(&claim.project_slug)?;
        if let Some(hook) = hook
            && let Err(error) = adapter.run_setup_hook(
                &claim.path,
                &hook,
                &claim.project_slug,
                claim.record_id,
                branch,
                base,
            )
        {
            return Err(mark_for_cleanup(managed, claim.record_id, error));
        }
        if adapter.assess(&claim.path).checkout_invalid() {
            return Err(mark_for_cleanup(
                managed,
                claim.record_id,
                RegistrationError::new(
                    "managed-worktree-invalid",
                    "the Managed Worktree checkout is missing or invalid after its Setup Hook ran",
                ),
            ));
        }
        managed.activate_worktree_claim(claim.record_id)
    }

    /// Adopts an unclaimed checkout at the Task's fixed path, if it is a checkout of the
    /// Project's repository.
    ///
    /// # Errors
    /// Returns eligibility, placement, repository or Claim errors.
    pub fn recover_managed_worktree(
        &self,
        record_id: u64,
    ) -> Result<WorktreeClaim, RegistrationError> {
        let managed = self.managed_worktrees()?;
        let record = self.eligible_task(record_id)?;
        let project = managed.project(&record.project_slugs[0])?;
        let path = managed.worktree_path(record_id)?;
        validate_managed_worktree_placement(&path)?;
        self.worktree_adapter()?
            .validate_recovery(&project.project_root, &path)?;
        managed.recover_worktree_claim(record_id, &path)
    }

    /// Configures a registered Project's Setup Hook.
    ///
    /// # Errors
    ///
    /// Returns persistence or Project-validation failures.
    pub fn set_project_setup_hook(
        &self,
        project_slug: &str,
        hook: Option<&str>,
    ) -> Result<(), RegistrationError> {
        self.managed_worktrees()?
            .set_project_setup_hook(project_slug, hook)
    }

    /// Returns a registered Project's Setup Hook, if it has one.
    ///
    /// # Errors
    ///
    /// Returns persistence or Project-validation failures.
    pub fn project_setup_hook(
        &self,
        project_slug: &str,
    ) -> Result<Option<String>, RegistrationError> {
        self.managed_worktrees()?.project_setup_hook(project_slug)
    }

    /// Lists every Claim in a Workspace, with its Record's status and safety.
    ///
    /// # Errors
    /// Returns invalid selection or persistence failures.
    pub fn list_workspace_managed_worktrees(
        &self,
        workspace: &str,
    ) -> Result<Vec<ManagedWorktreeInfo>, RegistrationError> {
        self.records.records_in_workspace(workspace)?;
        let managed = self.managed_worktrees()?;
        let mut result = Vec::new();
        for claim in managed.worktree_claims()? {
            let record = managed.show_record(claim.record_id)?;
            if record.workspace_id == workspace {
                result.push(self.assess_claim(claim, record.status)?);
            }
        }
        Ok(result)
    }

    /// Reports a Workspace's broken Claims, missing checkouts and unclaimed directories.
    /// It changes nothing.
    ///
    /// # Errors
    /// Returns invalid selection, persistence or filesystem failures.
    pub fn doctor_workspace_managed_worktrees(
        &self,
        workspace: &str,
    ) -> Result<WorktreeDoctorReport, RegistrationError> {
        let claims = self.list_workspace_managed_worktrees(workspace)?;
        let layout = self.workspace(workspace)?.root.join(".forge/worktrees");
        let mut unclaimed = Vec::new();
        for project in read_directories(&layout)? {
            for checkout in read_directories(&project)? {
                if !claims.iter().any(|info| info.claim.path == checkout) {
                    unclaimed.push(checkout);
                }
            }
        }
        unclaimed.sort();
        Ok(WorktreeDoctorReport {
            problems: claims
                .into_iter()
                .filter(|info| {
                    info.claim.state != WorktreeClaimState::Active || info.safety.checkout_invalid()
                })
                .collect(),
            unclaimed,
        })
    }

    /// Returns a Managed Worktree Claim, its Record's status and its local safety assessment.
    ///
    /// # Errors
    ///
    /// Returns a missing Claim or persistence failure.
    pub fn managed_worktree_info(
        &self,
        record_id: u64,
    ) -> Result<ManagedWorktreeInfo, RegistrationError> {
        let managed = self.managed_worktrees()?;
        let claim = managed.worktree_claim(record_id)?.ok_or_else(|| {
            RegistrationError::new("claim-not-found", "Task has no Managed Worktree Claim")
        })?;
        self.assess_claim(claim, managed.show_record(record_id)?.status)
    }

    /// A Claim's info, given its Record's status.
    fn assess_claim(
        &self,
        claim: WorktreeClaim,
        record_status: RecordStatus,
    ) -> Result<ManagedWorktreeInfo, RegistrationError> {
        let placed = claim.path == self.managed_worktrees()?.worktree_path(claim.record_id)?
            && validate_managed_worktree_placement(&claim.path).is_ok();
        let mut safety = if placed {
            self.worktree_adapter()?.assess(&claim.path)
        } else {
            WorktreeSafetyAssessment {
                facts: vec![WorktreeSafetyFact::PlacementInvalid],
            }
        };
        if record_status == RecordStatus::InProgress {
            safety.facts.push(WorktreeSafetyFact::TaskInProgress);
        }
        Ok(ManagedWorktreeInfo {
            claim,
            record_status,
            safety,
        })
    }

    /// Removes a Managed Worktree and clears its Claim, in any Claim state. Without `force`
    /// it refuses a dirty checkout, a HEAD in no remote-tracking branch, an In Progress
    /// Task, or a checkout whose state is unknown. A missing checkout needs no `force`.
    /// With `force`, a Claim outside the fixed path is cleared and nothing is deleted.
    /// Branches are never deleted, nor is a locked worktree.
    ///
    /// # Errors
    ///
    /// Returns an unsafe-removal, placement or Git failure.
    pub fn remove_managed_worktree(
        &self,
        record_id: u64,
        force: bool,
    ) -> Result<(), RegistrationError> {
        let managed = self.managed_worktrees()?;
        let info = self.managed_worktree_info(record_id)?;
        let misplaced = info.safety.has(WorktreeSafetyFact::PlacementInvalid);
        if misplaced && !force {
            return Err(RegistrationError::new(
                "unsafe-removal",
                format!(
                    "the Claim's checkout is outside the fixed Workspace layout ({}); nothing was removed, and --force clears the Claim without deleting anything",
                    info.safety.blockers_text()
                ),
            ));
        }
        if !force && !info.safety.removable() {
            return Err(RegistrationError::new(
                "unsafe-removal",
                format!(
                    "the Managed Worktree cannot be ordinarily removed ({}); --force removes it anyway",
                    info.safety.blockers_text()
                ),
            ));
        }
        if !misplaced {
            let project = managed.project(&info.claim.project_slug)?;
            self.worktree_adapter()?
                .remove(&project.project_root, &info.claim.path, force)?;
        }
        managed.delete_worktree_claim(record_id)
    }
}

/// Marks a Claim whose creation failed with `error` for cleanup. If marking fails too,
/// the returned error keeps both causes.
fn mark_for_cleanup(
    managed: &dyn ManagedWorktreeRepository,
    record_id: u64,
    error: RegistrationError,
) -> RegistrationError {
    match managed.require_worktree_claim_cleanup(record_id) {
        Ok(_) => error,
        Err(marking) => RegistrationError::new(
            error.code,
            format!(
                "{}; marking the Claim cleanup-required also failed ({}): {}",
                error.message, marking.code, marking.message
            ),
        ),
    }
}

/// The directories directly inside `path`, none if it does not exist.
fn read_directories(path: &Path) -> Result<Vec<PathBuf>, RegistrationError> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => {
            return Err(RegistrationError::new(
                "worktree-layout-unreadable",
                format!("cannot read `{}`: {error}", path.display()),
            ));
        }
    };
    let mut directories = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            RegistrationError::new(
                "worktree-layout-unreadable",
                format!("cannot read `{}`: {error}", path.display()),
            )
        })?;
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            directories.push(entry.path());
        }
    }
    Ok(directories)
}
