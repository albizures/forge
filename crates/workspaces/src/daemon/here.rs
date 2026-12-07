//! Where a caller is: the Workspace whose root holds its working directory, and the Project whose
//! Repository is the deepest one holding it.
use super::{Shared, select};
use crate::{
    failure::{Failure, Word},
    layout,
    paths::printable,
    repositories,
    wire::here::{Here, Position, ProjectPosition},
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
    let project = if in_worktree_root {
        None
    } else {
        shared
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
            .map(|(project, repository_path)| ProjectPosition {
                reference: format!("{}/{}", workspace.id, project.slug),
                repository: project.repository,
                repository_path,
            })
    };
    Ok(Position { workspace, project })
}
