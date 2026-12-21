//! `forge-workspaces here`: which Workspace, and which Project and Managed Worktree in it, the
//! working directory is in.
use super::{Caller, Stopped};
use crate::{paths::printable, wire::here::Here};
use std::fmt::Write as _;

pub(super) fn run(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    // The daemon ignores `--workspace` here: only the working directory says where the caller is.
    let position = caller.client()?.call(&Here {
        scope: caller.scope()?,
    })?;
    caller.show(&position, || {
        let mut shown = format!(
            "workspace        {}\nroot             {}\nSource Repository: {}\n",
            position.workspace.workspace.id,
            printable(&position.workspace.workspace.root),
            position.workspace.source_repository.as_ref().map_or_else(
                || "none".to_owned(),
                |source| format!("{} ({})", source.id, printable(&source.repository))
            ),
        );
        if let Some(project) = &position.project {
            let _ = write!(
                shown,
                "project          {}\nrepository path  {}\n",
                project.id,
                printable(&project.repository_path)
            );
        }
        if let Some(worktree) = &position.worktree {
            let _ = write!(
                shown,
                "worktree         {}\nworktree path    {}\nstate            {}\nbranch           {}\n",
                worktree.id,
                printable(&worktree.path),
                worktree.state.text(),
                worktree.branch.as_deref().map_or_else(|| "(none)".to_owned(), printable),
            );
        }
        shown
    })
}
