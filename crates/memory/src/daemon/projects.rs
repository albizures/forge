//! Registering, listing and removing Projects.
use super::Shared;
use crate::{
    failure::Failure,
    ids::ProjectId,
    wire::project::{
        AddProject, ListProjects, Project, ProjectAdded, ProjectRemoved, RemoveProject,
    },
};

pub(super) fn add(shared: &Shared, request: &AddProject) -> Result<ProjectAdded, Failure> {
    let id = ProjectId::parse(&request.id)?;
    let new = shared.store.add_project(&id)?;
    if new {
        tracing::info!(project = %id, "project added");
    }
    Ok(ProjectAdded {
        project: Project { id },
        new,
    })
}

pub(super) fn list(
    shared: &Shared,
    ListProjects {}: &ListProjects,
) -> Result<Vec<Project>, Failure> {
    let ids = shared.store.projects()?;
    Ok(ids.into_iter().map(|id| Project { id }).collect())
}

pub(super) fn remove(shared: &Shared, request: &RemoveProject) -> Result<ProjectRemoved, Failure> {
    let id = ProjectId::parse(&request.id)?;
    shared.store.remove_project(&id)?;
    tracing::info!(project = %id, "project removed");
    Ok(ProjectRemoved { id })
}
