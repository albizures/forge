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
        let workspace = &position.workspace;
        let mut shown = String::new();
        line(&mut shown, "workspace", &workspace.registered.id);
        line(&mut shown, "root", &printable(&workspace.registered.root));
        let source = workspace.source_repository.as_ref().map_or_else(
            || "none".to_owned(),
            |source| format!("{} ({})", source.id, printable(&source.repository)),
        );
        line(&mut shown, "source repository", &source);
        if let Some(project) = &position.project {
            line(&mut shown, "project", &project.id);
            line(
                &mut shown,
                "repository path",
                &printable(&project.repository_path),
            );
        }
        if let Some(worktree) = &position.worktree {
            line(&mut shown, "worktree", &worktree.id);
            line(&mut shown, "worktree path", &printable(&worktree.path));
            line(&mut shown, "state", &worktree.state.text());
            let branch = worktree
                .branch
                .as_deref()
                .map_or_else(|| "(none)".to_owned(), printable);
            line(&mut shown, "branch", &branch);
        }
        shown
    })
}

/// One labelled line, its value in the column after the longest label, `source repository`.
fn line(shown: &mut String, label: &str, value: &dyn std::fmt::Display) {
    let _ = writeln!(shown, "{label:<17} {value}");
}
