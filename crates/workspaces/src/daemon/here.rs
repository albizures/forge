//! Where a caller is: the Workspace whose root holds its working directory, then the Managed
//! Worktree holding it, or else the Project whose Repository is the deepest one holding it.
use super::{Shared, root_links::SourceSearch, select};
use crate::{
    failure::{Failure, Word},
    layout, linked,
    paths::printable,
    repositories,
    store::ProjectLink,
    wire::{
        here::{Here, Position, ProjectPosition, WorkspacePosition, WorktreePosition},
        workspace::Workspace,
    },
};
use std::path::Path;

pub(super) fn here(shared: &Shared, request: &Here) -> Result<Position, Failure> {
    let Some(workspace) = select::containing(shared, &request.scope)? else {
        return Err(Failure::new(
            Word::NotInWorkspace,
            format!(
                "{} is inside no Workspace Root.",
                printable(&request.scope.cwd)
            ),
        )
        .hint("forge-workspaces workspace list"));
    };
    let workspace = with_source(shared, workspace)?;
    let root = Path::new(&workspace.registered.root);
    let cwd = Path::new(&request.scope.cwd);
    // The Worktree Root holds only Managed Worktrees, never a Repository's own folders.
    let in_worktree_root = cwd.strip_prefix(root).is_ok_and(layout::in_a_worktree_root);
    if in_worktree_root {
        return in_a_worktree(shared, workspace, cwd);
    }
    let project = shared
        .store
        .projects(&workspace.registered)?
        .into_iter()
        .map(|project| {
            let path = repositories::absolute(&workspace.registered.root, &project.repository);
            (project, path)
        })
        .filter(|(_, path)| cwd.starts_with(path))
        // Nested Repositories: the deepest one holding the working directory wins.
        .max_by_key(|(_, path)| Path::new(path).components().count())
        .map(|(project, _)| position(project));
    Ok(Position {
        workspace,
        project,
        worktree: None,
    })
}

/// The Workspace with its Source Repository, if it has exactly one. Having none, or several
/// candidates, is no failure here: only the Root Link commands refuse it.
fn with_source(shared: &Shared, workspace: Workspace) -> Result<WorkspacePosition, Failure> {
    let source_repository = SourceSearch::find(shared, &workspace)?
        .project()
        .map(position);
    Ok(WorkspacePosition {
        registered: workspace,
        source_repository,
    })
}

/// Inside the Worktree Root: the Managed Worktree whose fixed path holds the working directory,
/// if the store has it, and else only the Workspace.
fn in_a_worktree(
    shared: &Shared,
    workspace: WorkspacePosition,
    cwd: &Path,
) -> Result<Position, Failure> {
    let found = match layout::locate(&workspace.registered, cwd) {
        Some(key) => shared.store.worktree(&key)?.map(|state| (key, state)),
        None => None,
    };
    let Some((key, state)) = found else {
        return Ok(Position {
            workspace,
            project: None,
            worktree: None,
        });
    };
    let path = key.path();
    let project = shared.store.project(&workspace.registered, &key.project)?;
    Ok(Position {
        project: Some(position(project)),
        worktree: Some(WorktreePosition {
            id: key.id,
            branch: linked::branch(&shared.git, &path),
            path: path.to_string_lossy().into_owned(),
            state,
        }),
        workspace,
    })
}

fn position(project: ProjectLink) -> ProjectPosition {
    let repository_path = repositories::absolute(&project.workspace.root, &project.repository);
    ProjectPosition {
        id: project.id,
        repository: project.repository,
        repository_path,
    }
}
