//! `forge-records project`: the selected Workspace's Projects, each a Slug and an optional
//! Remote URL. No folder, no git.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    ProjectAddRequest, ProjectApiClient, ProjectEditRequest, ProjectListRequest,
    ProjectRemoveRequest, ProjectResponse, RecordSelection, SelectedRecordRequest,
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
    let client = caller.client()?;
    let selection = RecordSelection {
        workspace: caller.workspace.clone(),
        cwd: Some(caller.cwd()?),
    };
    match args.command {
        ProjectCommand::Add { slug, remote_url } => {
            let project = answer(client.add(selected_with(
                &selection,
                ProjectAddRequest { slug, remote_url },
            )))
            .await
            .map_err(|failure| {
                if failure.word == "project-exists" {
                    failure.hint("forge-records project list")
                } else {
                    failure
                }
            })?;
            caller.show(&project, || project.reference.clone())
        }
        ProjectCommand::List => {
            let list = answer(ProjectApiClient::list(
                &client,
                selected_with(&selection, ProjectListRequest {}),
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
            let project = answer(client.edit(selected_with(
                &selection,
                ProjectEditRequest {
                    project,
                    remote_url,
                },
            )))
            .await?;
            caller.show(&project, || row(&project))
        }
        ProjectCommand::Remove { project } => {
            let removed =
                answer(client.remove(selected_with(&selection, ProjectRemoveRequest { project })))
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

/// A request routed by `--workspace` and the working directory, as Record requests are.
fn selected_with<T>(selection: &RecordSelection, record: T) -> SelectedRecordRequest<T> {
    SelectedRecordRequest {
        selection: selection.clone(),
        record,
    }
}
