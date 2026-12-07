//! Where the caller is: its Workspace, and the Project and Managed Worktree in it.
use super::{Operation, scope::Scope, workspace::Workspace, worktree::State};
use crate::ids::Id;
use serde::{Deserialize, Serialize};

/// Asks where the caller's working directory is. `--workspace` selects nothing here: the answer
/// comes from the working directory alone.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Here {
    pub(crate) scope: Scope,
}

/// Where the working directory is. Each part is absent, never empty, when the working directory
/// is in none; a part added later is optional, so the existing ones keep their meaning.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Position {
    pub(crate) workspace: Workspace,
    /// The Project of the Managed Worktree holding the working directory, or else the Project
    /// whose Repository is the deepest one holding it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project: Option<ProjectPosition>,
    /// The Managed Worktree holding the working directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worktree: Option<WorktreePosition>,
}

/// The Project part of a [`Position`].
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectPosition {
    /// `<workspace-id>/<slug>`.
    pub(crate) reference: String,
    /// Relative to the Workspace Root; `.` for the root itself.
    pub(crate) repository: String,
    /// Absolute, under the Workspace Root.
    pub(crate) repository_path: String,
}

/// The Managed Worktree part of a [`Position`].
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct WorktreePosition {
    /// The Worktree Id.
    pub(crate) id: Id,
    /// Absolute: `<workspace-root>/.forge-workspaces/<slug>/<worktree-id>`.
    pub(crate) path: String,
    pub(crate) state: State,
    /// The branch checked out, read from its HEAD when the daemon answered: none when HEAD is
    /// detached or the worktree is missing.
    pub(crate) branch: Option<String>,
}

impl Operation for Here {
    const PATH: &'static str = "/here";
    type Answer = Position;
}
