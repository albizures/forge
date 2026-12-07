//! Registering and listing Workspaces.
use super::Operation;
use crate::ids::Id;
use serde::{Deserialize, Serialize};

/// A Workspace as it is registered.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Workspace {
    pub(crate) id: Id,
    /// Canonical and absolute.
    pub(crate) root: String,
}

/// Registers a Workspace. The daemon checks the id and resolves the root.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct AddWorkspace {
    pub(crate) id: String,
    /// Absolute, as the CLI was given it.
    pub(crate) root: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct WorkspaceAdded {
    pub(crate) workspace: Workspace,
    /// False when it was already registered exactly so.
    pub(crate) new: bool,
}

impl Operation for AddWorkspace {
    const PATH: &'static str = "/workspace/add";
    type Answer = WorkspaceAdded;
}

/// Lists every Workspace.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ListWorkspaces {}

impl Operation for ListWorkspaces {
    const PATH: &'static str = "/workspace/list";
    type Answer = Vec<Workspace>;
}
