//! Registering, listing, inspecting, editing, moving and removing Projects. The Repository is
//! checked on the filesystem and with git before the store's transaction, which checks the
//! registrations and the Managed Worktrees.
use super::{Shared, select};
use crate::{
    failure::{Failure, Word},
    ids::ProjectReference,
    repositories,
    store::Registration,
    wire::project::{
        AddProject, EditProject, Fact, ListProjects, MoveProject, Project, ProjectAdded,
        ProjectInfo, ProjectList, ProjectMoved, ProjectRemoved, RemoveProject, ShowProject,
    },
};
use std::path::Path;

pub(super) fn add(shared: &Shared, request: &AddProject) -> Result<ProjectAdded, Failure> {
    let (workspace, slug) = select::new_project(shared, &request.scope, &request.project)?;
    let setup_hook = request.setup_hook.as_deref().map(setup_hook).transpose()?;
    let repository = repositories::check(
        &shared.git,
        Path::new(&workspace.root),
        Path::new(&request.path),
    )?;
    let added = shared.store.add_project(&Registration {
        workspace,
        slug,
        repository,
        setup_hook,
    })?;
    if added.new {
        tracing::info!(workspace = %added.project.workspace.id, project = %added.project.slug, "project added");
    }
    Ok(ProjectAdded {
        project: shown(added.project),
        new: added.new,
    })
}

pub(super) fn list(shared: &Shared, request: &ListProjects) -> Result<ProjectList, Failure> {
    let workspace = select::workspace(shared, &request.scope)?;
    let projects = shared.store.projects(&workspace)?;
    Ok(ProjectList {
        workspace: workspace.id,
        projects: projects.into_iter().map(shown).collect(),
    })
}

pub(super) fn info(shared: &Shared, request: &ShowProject) -> Result<ProjectInfo, Failure> {
    let project = select::project(shared, &request.scope, &request.project)?;
    let managed_worktrees = shared
        .store
        .worktrees(&project.workspace, Some(&project.slug))?
        .len();
    Ok(ProjectInfo {
        project: shown(project),
        managed_worktrees: u64::try_from(managed_worktrees).unwrap_or(u64::MAX),
    })
}

pub(super) fn edit(shared: &Shared, request: &EditProject) -> Result<Project, Failure> {
    let project = select::project(shared, &request.scope, &request.project)?;
    let setup_hook = request.setup_hook.as_deref().map(setup_hook).transpose()?;
    let edited =
        shared
            .store
            .set_setup_hook(&project.workspace, &project.slug, setup_hook.as_deref())?;
    // Not the hook itself, which may hold anything.
    tracing::info!(workspace = %edited.workspace.id, project = %edited.slug, "setup hook changed");
    Ok(shown(edited))
}

/// Re-points a Project at another Repository in its Workspace Root, under the same checks as
/// adding one. In the mutation lane, so that no create runs from the old Repository meanwhile.
pub(super) fn r#move(shared: &Shared, request: &MoveProject) -> Result<ProjectMoved, Failure> {
    let _lane = shared.mutation_lane();
    let project = select::project(shared, &request.scope, &request.project)?;
    let repository = repositories::check(
        &shared.git,
        Path::new(&project.workspace.root),
        Path::new(&request.path),
    )?;
    if repository == project.repository {
        return Ok(ProjectMoved {
            project: shown(project),
            moved: false,
        });
    }
    let moved = shared.store.move_project(&project, &repository)?;
    tracing::info!(workspace = %moved.workspace.id, project = %moved.slug, "project moved");
    Ok(ProjectMoved {
        project: shown(moved),
        moved: true,
    })
}

/// Removes a Project's registration, leaving its Repository as it is. In the mutation lane, so
/// that no create runs in it meanwhile.
pub(super) fn remove(shared: &Shared, request: &RemoveProject) -> Result<ProjectRemoved, Failure> {
    let _lane = shared.mutation_lane();
    let Registration {
        workspace, slug, ..
    } = select::project(shared, &request.scope, &request.project)?;
    shared.store.remove_project(&workspace, &slug)?;
    tracing::info!(workspace = %workspace.id, project = %slug, "project removed");
    Ok(ProjectRemoved {
        reference: ProjectReference::new(&workspace.id, &slug).to_string(),
    })
}

/// Refuses a Setup Hook that would do nothing.
fn setup_hook(hook: &str) -> Result<String, Failure> {
    if hook.trim().is_empty() {
        return Err(Failure::new(
            Word::InvalidSetupHook,
            "a Setup Hook cannot be empty. Clear it with --clear-setup-hook instead.",
        ));
    }
    Ok(hook.to_owned())
}

/// A Project as its caller sees it, with what is true of it now.
fn shown(project: Registration) -> Project {
    let reference = project.reference().to_string();
    let Registration {
        workspace,
        slug,
        repository,
        setup_hook,
    } = project;
    let repository_path = repositories::absolute(&workspace.root, &repository);
    let facts = if repositories::is_present(Path::new(&repository_path)) {
        Vec::new()
    } else {
        vec![Fact::RepositoryMissing]
    };
    Project {
        reference,
        workspace: workspace.id,
        slug,
        repository,
        repository_path,
        setup_hook,
        facts,
    }
}
