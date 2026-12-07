//! Where a caller is: the Workspace whose root holds its working directory, then the Managed
//! Worktree holding it, or else the Project whose Repository is the deepest one holding it.
use super::{Shared, select};
use crate::{
    failure::{Failure, Word},
    layout, linked,
    paths::printable,
    repositories,
    store::Registration,
    wire::{
        here::{Here, Position, ProjectPosition, WorktreePosition},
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
    let root = Path::new(&workspace.root);
    let cwd = Path::new(&request.scope.cwd);
    // The Worktree Root holds only Managed Worktrees, never a Repository's own folders.
    let in_worktree_root = cwd.strip_prefix(root).is_ok_and(layout::in_a_worktree_root);
    if in_worktree_root {
        return in_a_worktree(shared, workspace, cwd);
    }
    let project = shared
        .store
        .projects(&workspace)?
        .into_iter()
        .map(|project| {
            let path = repositories::absolute(&workspace.root, &project.repository);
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

/// Inside the Worktree Root: the Managed Worktree whose fixed path holds the working directory,
/// if the store has it, and else only the Workspace.
fn in_a_worktree(shared: &Shared, workspace: Workspace, cwd: &Path) -> Result<Position, Failure> {
    let root = Path::new(&workspace.root);
    let found = match layout::locate(root, cwd) {
        Some((slug, id)) => shared
            .store
            .worktree(&workspace, &slug, &id)?
            .map(|state| (slug, id, state)),
        None => None,
    };
    let Some((slug, id, state)) = found else {
        return Ok(Position {
            workspace,
            project: None,
            worktree: None,
        });
    };
    let path = layout::worktree_path(root, &slug, &id);
    let project = shared.store.project(&workspace, &slug)?;
    Ok(Position {
        project: Some(position(project)),
        worktree: Some(WorktreePosition {
            id,
            branch: linked::branch(&shared.git, &path),
            path: path.to_string_lossy().into_owned(),
            state,
        }),
        workspace,
    })
}

fn position(project: Registration) -> ProjectPosition {
    let repository_path = repositories::absolute(&project.workspace.root, &project.repository);
    ProjectPosition {
        reference: format!("{}/{}", project.workspace.id, project.slug),
        repository: project.repository,
        repository_path,
    }
}
