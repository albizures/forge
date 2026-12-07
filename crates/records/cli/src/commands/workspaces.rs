//! `forge-records workspace` and `forge-records here`: Workspaces by id, and the Workspace
//! Markers that link folders to them.
use crate::{
    Caller, client::answer, failure::Failure, marker, paths::printable, selection::Source,
};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    ProjectApiClient, ProjectListRequest, SelectedRecordRequest, WorkspaceApiClient,
    WorkspaceIdRequest,
};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Workspace is a Workspace Id and nothing else: 1 to 64 ASCII letters, digits, '-' and '_', starting with a letter or digit. Ids never change. A folder is linked to a Workspace by a .forge-records Workspace Marker holding only `workspace = \"<id>\"`; commands run in or below it work in that Workspace unless --workspace or a Project Reference names another. Markers never nest. Removing a Workspace removes its Projects and is refused while it holds any Record; it never touches files or markers."
)]
pub(crate) struct WorkspaceArgs {
    #[command(subcommand)]
    command: WorkspaceCommand,
}

#[derive(Debug, Subcommand)]
enum WorkspaceCommand {
    /// Register a Workspace by its id.
    Add { id: String },
    /// List every Workspace Id; needs no selected Workspace.
    List,
    /// Remove a Workspace and its Projects, refused while any Record belongs to it.
    Remove { id: String },
    /// Write a .forge-records Workspace Marker naming <id> into <dir>.
    Link {
        id: String,
        /// The folder to link; the current directory by default.
        dir: Option<PathBuf>,
    },
    /// Delete the .forge-records Workspace Marker in <dir>, and only there.
    Unlink {
        /// The folder to unlink; the current directory by default.
        dir: Option<PathBuf>,
    },
}

pub(super) async fn run(args: WorkspaceArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let id = match &args.command {
        WorkspaceCommand::Add { id }
        | WorkspaceCommand::Remove { id }
        | WorkspaceCommand::Link { id, .. } => Some(id),
        WorkspaceCommand::List | WorkspaceCommand::Unlink { .. } => None,
    };
    // The id is an explicit selector too: a contradictory --workspace is refused, not ignored.
    if let (Some(id), Some(flag)) = (id, caller.workspace.as_ref())
        && id != flag
    {
        return Err(Failure::refused(
            "workspace-conflict",
            format!("--workspace {flag} and the Workspace Id {id} differ."),
        ));
    }
    match args.command {
        WorkspaceCommand::Add { id } => {
            let client = caller.client()?;
            let added = answer(WorkspaceApiClient::add(&client, WorkspaceIdRequest { id }))
                .await
                .map_err(|failure| {
                    if failure.word == "workspace-exists" {
                        failure.hint("forge-records workspace list")
                    } else {
                        failure
                    }
                })?;
            caller.show(&added, || added.id.clone())
        }
        WorkspaceCommand::List => {
            let list = answer(WorkspaceApiClient::list(&caller.client()?)).await?;
            caller.show(&list, || {
                list.workspaces
                    .iter()
                    .map(|workspace| workspace.id.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        WorkspaceCommand::Remove { id } => {
            answer(WorkspaceApiClient::remove(
                &caller.client()?,
                WorkspaceIdRequest { id: id.clone() },
            ))
            .await?;
            caller.show(&json!({"id": id, "removed": true}), || {
                format!("Removed {id}")
            })
        }
        WorkspaceCommand::Link { id, dir } => link(id, dir.as_deref(), caller).await,
        WorkspaceCommand::Unlink { dir } => unlink(dir.as_deref(), caller),
    }
}

/// The folder a link or unlink is about: `<dir>`, or the current directory.
fn folder(dir: Option<&Path>, caller: &Caller<'_>) -> Result<PathBuf, Failure> {
    marker::canonical_directory(&caller.absolute(dir.unwrap_or(Path::new(".")))?)
}

async fn link(id: String, dir: Option<&Path>, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let folder = folder(dir, caller)?;
    answer(WorkspaceApiClient::get(
        &caller.client()?,
        WorkspaceIdRequest { id: id.clone() },
    ))
    .await
    .map_err(|failure| {
        if failure.word == "unknown-workspace" {
            failure.hint(format!("forge-records workspace add {id}"))
        } else {
            failure
        }
    })?;
    if let Some(above) = marker::above(&folder)? {
        return Err(Failure::refused(
            "marker-above",
            format!(
                "the Workspace Marker {} (Workspace {}) already covers {}; markers never nest.",
                printable(&above.path.to_string_lossy()),
                above.workspace,
                printable(&folder.to_string_lossy())
            ),
        ));
    }
    let path = folder.join(marker::FILE);
    let written = match marker::in_folder(&folder)? {
        Some(existing) if existing.workspace == id => false,
        Some(existing) => {
            return Err(Failure::refused(
                "marker-exists",
                format!(
                    "{} already links Workspace {}.",
                    printable(&path.to_string_lossy()),
                    existing.workspace
                ),
            )
            .hint(format!(
                "forge-records workspace unlink {}",
                printable(&folder.to_string_lossy())
            )));
        }
        None => {
            std::fs::write(&path, marker::text(&id)).map_err(|error| {
                Failure::refused(
                    "refused",
                    format!(
                        "{} could not be written ({error}).",
                        printable(&path.to_string_lossy())
                    ),
                )
            })?;
            true
        }
    };
    let shown = printable(&path.to_string_lossy());
    caller.show(
        &json!({"workspace": id, "marker": path, "written": written}),
        || {
            if written {
                format!("Linked {shown} to {id}")
            } else {
                format!("{shown} already links {id}")
            }
        },
    )
}

fn unlink(dir: Option<&Path>, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let folder = folder(dir, caller)?;
    let path = folder.join(marker::FILE);
    std::fs::remove_file(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Failure::refused(
                "no-marker",
                format!(
                    "{} holds no Workspace Marker.",
                    printable(&folder.to_string_lossy())
                ),
            )
        } else {
            Failure::refused(
                "refused",
                format!(
                    "{} could not be removed ({error}).",
                    printable(&path.to_string_lossy())
                ),
            )
        }
    })?;
    let shown = printable(&path.to_string_lossy());
    caller.show(&json!({"marker": path, "removed": true}), || {
        format!("Removed {shown}")
    })
}

/// `forge-records here`: the selected Workspace, where the choice came from, and its Projects.
pub(super) async fn here(caller: &mut Caller<'_>) -> Result<(), Failure> {
    let selected = caller.select(&[])?;
    let list = answer(ProjectApiClient::list(
        &caller.client()?,
        SelectedRecordRequest::selected(selected.workspace.clone(), ProjectListRequest {}),
    ))
    .await?;
    let source = match &selected.source {
        Source::Marker { path } => printable(&path.to_string_lossy()),
        Source::Flag | Source::ProjectReference => "--workspace".to_owned(),
    };
    caller.show(
        &json!({"workspace": selected.workspace, "source": selected.source, "projects": list.projects}),
        || {
            let mut lines = vec![
                format!("Workspace {}", selected.workspace),
                format!("Source {source}"),
            ];
            lines.extend(list.projects.iter().map(|project| {
                format!(
                    "Project {}\t{}",
                    project.reference,
                    project.remote_url.as_deref().unwrap_or_default()
                )
            }));
            lines.join("\n")
        },
    )
}
