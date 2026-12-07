//! `forge-workspaces here`: which Workspace, and which Project in it, the working directory is in.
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
            "workspace        {}\nroot             {}\n",
            position.workspace.id,
            printable(&position.workspace.root)
        );
        if let Some(project) = &position.project {
            let _ = write!(
                shown,
                "project          {}\nrepository path  {}\n",
                project.reference,
                printable(&project.repository_path)
            );
        }
        shown
    })
}
