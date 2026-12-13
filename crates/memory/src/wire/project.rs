//! Registering, listing and removing Projects.
use super::Operation;
use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};

/// A Project as it is registered.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Project {
    pub(crate) id: ProjectId,
}

/// Registers a Project. The daemon checks the id.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct AddProject {
    pub(crate) id: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectAdded {
    pub(crate) project: Project,
    /// False when it was already registered.
    pub(crate) new: bool,
}

impl Operation for AddProject {
    const PATH: &'static str = "/project/add";
    type Answer = ProjectAdded;
}

/// Lists every Project.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ListProjects {}

impl Operation for ListProjects {
    const PATH: &'static str = "/project/list";
    type Answer = Vec<Project>;
}

/// Removes a Project. The daemon checks the id.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RemoveProject {
    pub(crate) id: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ProjectRemoved {
    pub(crate) id: ProjectId,
}

impl Operation for RemoveProject {
    const PATH: &'static str = "/project/remove";
    type Answer = ProjectRemoved;
}
