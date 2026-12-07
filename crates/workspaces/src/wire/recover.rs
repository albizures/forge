//! Registering again a Managed Worktree that git has at its fixed path and the store lacks.
use super::{
    Operation,
    scope::Scope,
    worktree::{SetupHook, Worktree},
};
use serde::{Deserialize, Serialize};

/// Adopts the linked worktree at a Managed Worktree's fixed path: `ready`, or `hook-pending` with
/// the Setup Hook to run when `run_hook` asks for it and the Project has one.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RecoverWorktree {
    pub(crate) scope: Scope,
    /// The Project's selector: a Slug or a Project Reference.
    pub(crate) project: String,
    pub(crate) id: String,
    pub(crate) run_hook: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct WorktreeRecovered {
    pub(crate) worktree: Worktree,
    /// When it is `hook-pending`, the Setup Hook the caller runs in it.
    pub(crate) setup_hook: Option<SetupHook>,
}

impl Operation for RecoverWorktree {
    const PATH: &'static str = "/worktree/recover";
    type Answer = WorktreeRecovered;
}
