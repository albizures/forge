//! `forge-records project`: the selected Workspace's Projects, each a Slug and an optional
//! Remote URL. No folder, no git.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    ProjectAddRequest, ProjectApiClient, ProjectEditRequest, ProjectListRequest,
    ProjectRemoveRequest, ProjectResponse,
};

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Project is a Slug in one Workspace, with an optional Remote URL. Name a Project by its Project Reference <workspace>/<slug>, or by its Slug in the selected Workspace; it is never found from the current directory. Slugs have 1 to 64 ASCII letters, digits, '-' and '_', start with a letter or digit, are unique in a Workspace and never change. The Remote URL is a label, stored as typed and never checked against git."
)]
pub(crate) struct ProjectArgs {
    #[command(subcommand)]
    command: ProjectCommand,
}

#[derive(Debug, Subcommand)]
enum ProjectCommand {
    /// Register a Project in the selected Workspace.
    Add {
        slug: String,
        /// A label for the Project's repository, stored as typed and never checked.
        #[arg(long, value_name = "URL")]
        remote_url: Option<String>,
    },
    /// List the selected Workspace's Projects and their Remote URLs.
    List,
    /// Set or clear a Project's Remote URL; its Slug never changes.
    #[command(group(clap::ArgGroup::new("change").required(true).args(["remote_url", "clear_remote_url"])))]
    Edit {
        /// A Project Reference, or a Slug in the selected Workspace.
        project: String,
        #[arg(long, value_name = "URL")]
        remote_url: Option<String>,
        #[arg(long)]
        clear_remote_url: bool,
    },
    /// Remove a Project, refused while any Record has it in its Project Scope.
    Remove {
        /// A Project Reference, or a Slug in the selected Workspace.
        project: String,
    },
}

pub(super) async fn run(args: ProjectArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match args.command {
        ProjectCommand::Add { slug, remote_url } => {
            let endpoint = caller.endpoint()?;
            let project = answer(
                endpoint
                    .client
                    .add(endpoint.selected(ProjectAddRequest { slug, remote_url })),
            )
            .await
            .map_err(|failure| failure.hint_on("project-exists", "forge-records project list"))?;
            caller.show(&project, || {
                if project.added {
                    project.project.reference.clone()
                } else {
                    format!("{} (already registered)", project.project.reference)
                }
            })
        }
        ProjectCommand::List => {
            let endpoint = caller.endpoint()?;
            let list = answer(ProjectApiClient::list(
                &endpoint.client,
                endpoint.selected(ProjectListRequest {}),
            ))
            .await?;
            caller.show(&list, || {
                list.projects.iter().map(row).collect::<Vec<_>>().join("\n")
            })
        }
        ProjectCommand::Edit {
            project,
            remote_url,
            clear_remote_url: _,
        } => {
            let endpoint = caller.endpoint_for(&[&project])?;
            let project = answer(endpoint.client.edit(endpoint.selected(ProjectEditRequest {
                project,
                remote_url,
            })))
            .await?;
            caller.show(&project, || row(&project))
        }
        ProjectCommand::Remove { project } => {
            let endpoint = caller.endpoint_for(&[&project])?;
            let removed = answer(
                endpoint
                    .client
                    .remove(endpoint.selected(ProjectRemoveRequest { project })),
            )
            .await?;
            caller.show(&removed, || format!("Removed {}", removed.reference))
        }
    }
}

/// `<reference>\t<remote-url>`, with nothing after the tab when there is no Remote URL.
fn row(project: &ProjectResponse) -> String {
    format!(
        "{}\t{}",
        project.reference,
        project.remote_url.as_deref().unwrap_or_default()
    )
}
