//! Registering, listing, inspecting, editing, moving and removing Projects.
use super::{Operation, scope::Scope};
use crate::ids::Id;
use serde::{Deserialize, Serialize};

/// A Project as the caller sees it, through its Project Link in one Workspace.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Project {
    /// The Project Id.
    pub(crate) id: Id,
    pub(crate) workspace: Id,
    /// Relative to the Workspace Root; `.` for the root itself.
    pub(crate) repository: String,
    /// Absolute, under the Workspace Root.
    pub(crate) repository_path: String,
    pub(crate) setup_hook: Option<String>,
    pub(crate) facts: Vec<Fact>,
}

/// What the daemon found about a Project when it answered.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Fact {
    /// No repository is at the registered path any more.
    RepositoryMissing,
}

impl Fact {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::RepositoryMissing => "repository-missing",
        }
    }
}

/// Registers a Project. The daemon checks the Project Id and the Repository.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct AddProject {
    pub(crate) scope: Scope,
    /// The new Project's id, as the caller gave it.
    pub(crate) project: String,
    /// Absolute, as the CLI was given it.
    pub(crate) path: String,
    pub(crate) setup_hook: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectAdded {
    pub(crate) project: Project,
    /// False when it was already registered exactly so.
    pub(crate) new: bool,
    /// The other Workspaces that link it, by Workspace Id.
    pub(crate) other_workspaces: Vec<Id>,
}

impl Operation for AddProject {
    const PATH: &'static str = "/project/add";
    type Answer = ProjectAdded;
}

/// Lists the selected Workspace's Projects.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ListProjects {
    pub(crate) scope: Scope,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectList {
    pub(crate) workspace: Id,
    pub(crate) projects: Vec<Project>,
}

impl Operation for ListProjects {
    const PATH: &'static str = "/project/list";
    type Answer = ProjectList;
}

/// Lists every Project Link on the machine, wherever the caller is.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ListProjectLinks {}

impl Operation for ListProjectLinks {
    const PATH: &'static str = "/project/list-all";
    /// By Project Id, then by Workspace Id.
    type Answer = Vec<Project>;
}

/// Shows one Project.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ShowProject {
    pub(crate) scope: Scope,
    pub(crate) project: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectInfo {
    pub(crate) project: Project,
    pub(crate) managed_worktrees: u64,
    /// The other Workspaces that link it, by Workspace Id.
    pub(crate) other_workspaces: Vec<Id>,
}

impl Operation for ShowProject {
    const PATH: &'static str = "/project/info";
    type Answer = ProjectInfo;
}

/// Sets or clears a Project's Setup Hook.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct EditProject {
    pub(crate) scope: Scope,
    pub(crate) project: String,
    /// The new Setup Hook, or none to clear it.
    pub(crate) setup_hook: Option<String>,
}

impl Operation for EditProject {
    const PATH: &'static str = "/project/edit";
    type Answer = Project;
}

/// Re-points a Project at another Repository in its Workspace Root.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct MoveProject {
    pub(crate) scope: Scope,
    pub(crate) project: String,
    /// Absolute, as the CLI was given it.
    pub(crate) path: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectMoved {
    pub(crate) project: Project,
    /// False when it was already there.
    pub(crate) moved: bool,
}

impl Operation for MoveProject {
    const PATH: &'static str = "/project/move";
    type Answer = ProjectMoved;
}

/// Removes a Project from its Workspace. Its Repository is left as it is.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RemoveProject {
    pub(crate) scope: Scope,
    pub(crate) project: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectRemoved {
    /// The Project Id.
    pub(crate) project: Id,
    /// The Workspace that no longer links it.
    pub(crate) workspace: Id,
    /// The Workspaces that still link it, by Workspace Id; none when that was its last
    /// Project Link.
    pub(crate) other_workspaces: Vec<Id>,
}

impl Operation for RemoveProject {
    const PATH: &'static str = "/project/remove";
    type Answer = ProjectRemoved;
}
