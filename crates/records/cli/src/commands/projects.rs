//! `forge-records project`: the board's Projects, each a Project Id and an optional Remote URL.
//! No folder, no git.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    ProjectAddRequest, ProjectApiClient, ProjectEditRequest, ProjectRemoveRequest, ProjectResponse,
};

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Project is a Project Id, such as forge, with an optional Remote URL. It belongs to the whole board, and is never found from the current directory. Project Ids have 1 to 64 ASCII letters, digits, '-' and '_', start with a letter or digit, are unique and never change. The Remote URL is a label, stored as typed and never checked against git."
)]
pub(crate) struct ProjectArgs {
    #[command(subcommand)]
    command: ProjectCommand,
}

#[derive(Debug, Subcommand)]
enum ProjectCommand {
    /// Register a Project.
    Add {
        /// Its Project Id.
        #[arg(value_name = "PROJECT_ID")]
        id: String,
        /// A label for the Project's repository, stored as typed and never checked.
        #[arg(long, value_name = "URL")]
        remote_url: Option<String>,
    },
    /// List every Project and its Remote URL.
    List,
    /// Set or clear a Project's Remote URL; its id never changes.
    #[command(group(clap::ArgGroup::new("change").required(true).args(["remote_url", "clear_remote_url"])))]
    Edit {
        #[arg(value_name = "PROJECT_ID")]
        id: String,
        #[arg(long, value_name = "URL")]
        remote_url: Option<String>,
        #[arg(long)]
        clear_remote_url: bool,
    },
    /// Remove a Project, refused while any Record has it in its Project Scope.
    Remove {
        #[arg(value_name = "PROJECT_ID")]
        id: String,
    },
}

pub(super) async fn run(args: ProjectArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let client = caller.client()?;
    match args.command {
        ProjectCommand::Add { id, remote_url } => {
            let added = answer(client.add(ProjectAddRequest { id, remote_url }))
                .await
                .map_err(|failure| {
                    failure.hint_on("project-exists", "forge-records project list")
                })?;
            caller.show(&added, || {
                if added.added {
                    added.project.id.clone()
                } else {
                    format!("{} (already registered)", added.project.id)
                }
            })
        }
        ProjectCommand::List => {
            let list = answer(ProjectApiClient::list(&client)).await?;
            caller.show(&list, || {
                list.projects.iter().map(row).collect::<Vec<_>>().join("\n")
            })
        }
        ProjectCommand::Edit {
            id,
            remote_url,
            clear_remote_url: _,
        } => {
            let project = answer(ProjectApiClient::edit(
                &client,
                ProjectEditRequest { id, remote_url },
            ))
            .await?;
            caller.show(&project, || row(&project))
        }
        ProjectCommand::Remove { id } => {
            let removed = answer(client.remove(ProjectRemoveRequest { id })).await?;
            caller.show(&removed, || format!("Removed {}", removed.project))
        }
    }
}

/// `<project-id>\t<remote-url>`, with nothing after the tab when there is no Remote URL.
fn row(project: &ProjectResponse) -> String {
    format!(
        "{}\t{}",
        project.id,
        project.remote_url.as_deref().unwrap_or_default()
    )
}
