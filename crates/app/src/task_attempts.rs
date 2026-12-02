//! Observation of a Task's Managed Worktree deliverables.
use crate::{Application, RegistrationError, WorktreeClaimState, outcomes::Evidence};

impl Application {
    /// Observe, but never repair, a Task's deliverables.
    pub(crate) fn observe_task_evidence(&self, record: u64) -> Result<Evidence, RegistrationError> {
        let info = self.managed_worktree_info(record)?;
        if info.claim.state != WorktreeClaimState::Active
            || info
                .safety
                .facts
                .iter()
                .chain(&info.safety.blockers)
                .any(|fact| {
                    matches!(
                        fact.as_str(),
                        "dirty" | "checkout-missing" | "git-metadata-invalid"
                    )
                })
        {
            return Err(RegistrationError::new(
                "managed-worktree-invalid",
                format!(
                    "expected a clean active Managed Worktree; observed {}; investigate and explicitly resume",
                    info.safety.facts.join(", ")
                ),
            ));
        }
        let task = self.records.show_record(record)?;
        let project = self.records.project(&task.project_slugs[0])?;
        let base = self
            .managed_worktrees()?
            .task_base_commit(record)?
            .ok_or_else(|| {
                RegistrationError::new(
                    "task-base-commit-unavailable",
                    "Task has no persisted Base Commit",
                )
            })?;
        self.worktree_adapter()?.validate_recovery(
            &project.project_root,
            &info.claim.path,
            &crate::stacks::task_branch(record),
            &base,
        )?;
        Ok(Evidence::Repository {
            repository: project.project_root.display().to_string(),
            commit: self.inspector.head_commit(&info.claim.path)?,
        })
    }
}
