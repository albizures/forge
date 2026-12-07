//! Which Workspace a command runs in, chosen by the CLI before it calls the daemon: `--workspace`,
//! else the Workspace of a qualified Project Reference, else the nearest Workspace Marker above
//! the working directory, else `workspace-selection-required`. Only the chosen id is sent.
use crate::{
    failure::Failure,
    marker::{self, Marker},
};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The chosen Workspace and where the choice came from.
#[derive(Clone, Debug)]
pub(crate) struct Selected {
    pub(crate) workspace: String,
    pub(crate) source: Source,
}

/// Where a Workspace choice came from.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub(crate) enum Source {
    /// `--workspace`.
    #[serde(rename = "--workspace")]
    Flag,
    /// A qualified Project Reference.
    ProjectReference,
    /// The marker at `path`.
    Marker { path: PathBuf },
}

/// Chooses the Workspace. `projects` are the Projects the command names, each a Project
/// Reference or a bare Slug; `cwd` is where the walk starts.
/// # Errors
/// `workspace-conflict` when `--workspace` and a Project Reference disagree,
/// `cross-workspace-record` when Project References disagree, a marker failure, or
/// `workspace-selection-required`.
pub(crate) fn select(
    flag: Option<&str>,
    projects: &[&str],
    cwd: Option<&Path>,
) -> Result<Selected, Failure> {
    let mut referenced: Option<&str> = None;
    for project in projects {
        let Some((workspace, _)) = project.split_once('/') else {
            continue;
        };
        if let Some(flag) = flag.filter(|flag| *flag != workspace) {
            return Err(Failure::refused(
                "workspace-conflict",
                format!(
                    "--workspace {flag} and the Project Reference {project} name different Workspaces."
                ),
            ));
        }
        match referenced {
            Some(earlier) if earlier != workspace => {
                return Err(Failure::refused(
                    "cross-workspace-record",
                    format!(
                        "the Projects name the Workspaces {earlier} and {workspace}; a command works in one Workspace."
                    ),
                ));
            }
            _ => referenced = Some(workspace),
        }
    }
    if let Some(workspace) = flag {
        return Ok(Selected {
            workspace: workspace.to_owned(),
            source: Source::Flag,
        });
    }
    if let Some(workspace) = referenced {
        return Ok(Selected {
            workspace: workspace.to_owned(),
            source: Source::ProjectReference,
        });
    }
    let cwd = cwd.ok_or_else(|| {
        Failure::refused("invalid-folder", "the current directory cannot be read.")
    })?;
    match marker::nearest(cwd)? {
        Some(Marker { path, workspace }) => Ok(Selected {
            workspace,
            source: Source::Marker { path },
        }),
        None => Err(Failure::refused(
            "workspace-selection-required",
            "no Workspace is selected: pass --workspace <id>, or link this folder or one above it to a Workspace with forge-records workspace link.",
        )
        .hint("forge-records workspace link <id> [<dir>]")),
    }
}
