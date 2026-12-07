//! `forge-records workspace`.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    WorkspaceApiClient, WorkspaceCreateRequest, WorkspaceIdRequest, WorkspaceRenameRequest,
    WorkspaceSelectRequest,
};

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Forge Workspace has a fixed canonical filesystem root. Equal or overlapping roots (including symlink aliases) are rejected. IDs and roots are immutable; names are editable. Neither a Workspace root nor a Project root may lie under any folder named .forge. Projects must be main Git checkouts at or below the root. Removal requires no Projects or Records; it never deletes files. Root relocation and Project reparenting are unavailable."
)]
pub(crate) struct WorkspaceArgs {
    #[command(subcommand)]
    command: WorkspaceCommand,
}
#[derive(Debug, Subcommand)]
enum WorkspaceCommand {
    /// Register a fixed canonical filesystem root.
    Add {
        id: String,
        #[arg(long)]
        root: std::path::PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
    /// List every registration without requiring a selected Workspace.
    List,
    /// Inspect the explicitly selected Workspace, otherwise infer from cwd.
    Show,
    /// Identify the Workspace containing cwd, unless explicitly selected.
    Here,
    /// Change a display name, never its ID or root.
    Rename { id: String, name: String },
    /// Remove an empty registration; never delete files.
    Remove { id: String },
}

pub(super) async fn run(args: WorkspaceArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let value = request(&args, caller).await?;
    caller.show(&value, || {
        let rows = value.as_array().map_or_else(
            || {
                if value.is_null() {
                    Vec::new()
                } else {
                    vec![render(&value)]
                }
            },
            |values| values.iter().map(render).collect(),
        );
        rows.join("\n")
    })
}
fn render(value: &serde_json::Value) -> String {
    format!(
        "{}\t{}\t{}",
        value["id"].as_str().unwrap_or_default(),
        value["name"].as_str().unwrap_or_default(),
        value["root"].as_str().unwrap_or_default()
    )
}
async fn request(args: &WorkspaceArgs, caller: &Caller<'_>) -> Result<serde_json::Value, Failure> {
    let client = caller.client()?;
    let workspace = caller.workspace.clone();
    // IDs on management commands are explicit selectors too; do not silently
    // accept a contradictory global --workspace value.
    let id = match &args.command {
        WorkspaceCommand::Add { id, .. }
        | WorkspaceCommand::Rename { id, .. }
        | WorkspaceCommand::Remove { id } => Some(id),
        _ => None,
    };
    if let (Some(id), Some(selected)) = (id, workspace.as_ref())
        && id != selected
    {
        return Err(Failure::refused(
            "workspace-conflict",
            "Workspace selectors conflict",
        ));
    }
    let value = match &args.command {
        WorkspaceCommand::Add { id, root, name } => {
            let root = std::path::Path::new(&caller.cwd()?).join(root);
            serde_json::to_value(
                answer(client.create(WorkspaceCreateRequest {
                    id: id.clone(),
                    name: name.as_ref().unwrap_or(id).clone(),
                    root: root.to_string_lossy().into_owned(),
                }))
                .await?,
            )
        }
        WorkspaceCommand::List => serde_json::to_value(answer(client.list()).await?),
        WorkspaceCommand::Show | WorkspaceCommand::Here => serde_json::to_value(
            answer(client.select(WorkspaceSelectRequest {
                workspace,
                project_workspace: None,
                cwd: caller.cwd()?,
            }))
            .await?,
        ),
        WorkspaceCommand::Rename { id, name } => serde_json::to_value(
            answer(client.rename(WorkspaceRenameRequest {
                id: id.clone(),
                name: name.clone(),
            }))
            .await?,
        ),
        WorkspaceCommand::Remove { id } => {
            answer(client.remove(WorkspaceIdRequest { id: id.clone() })).await?;
            Ok(serde_json::json!({"id": id, "removed": true}))
        }
    };
    value.map_err(|error| Failure::unknown(error.to_string()))
}
