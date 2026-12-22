//! `forge-records record project`: which Projects a Record concerns, changed after it opened.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{ProjectScopeChangedResponse, RecordApiClient, RecordProjectRequest};

#[derive(Debug, Args)]
#[command(
    after_long_help = "These commands change one Record's Project Scope. To register a Project on the board, use forge-records project add. Only the named Record changes: its children keep their scopes, and new ones take the grown scope by default. A Done Record takes no change until it is reopened, and a Record opened with --no-projects never gains a Project. Every change is in the Update Log."
)]
pub(crate) struct RecordProjectArgs {
    #[command(subcommand)]
    command: RecordProjectCommand,
}

#[derive(Debug, Subcommand)]
enum RecordProjectCommand {
    /// Add one registered Project to a Record's Project Scope. Adding one it has changes nothing.
    ///
    /// Refused when its type's Project Count allows no more, or when its parent, or a Record it
    /// waits for through a pair with scope = "within", lacks the Project: add it there first.
    Add {
        /// The Record's id.
        #[arg(value_name = "ID")]
        record: u64,
        /// The Project's id, as `forge-records project list` shows it.
        #[arg(value_name = "PROJECT_ID")]
        project: String,
    },
}

pub(super) async fn run(args: RecordProjectArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let RecordProjectCommand::Add { record, project } = args.command;
    let request = RecordProjectRequest {
        record,
        project: project.clone(),
    };
    let changed = answer(caller.client()?.project_add(request))
        .await
        .map_err(|failure| {
            failure.hint_on(
                "record-done",
                format!("forge-records record reopen {record} --message <why>"),
            )
        })?;
    caller.show(&changed, || render_added(&changed, &project))
}

fn render_added(changed: &ProjectScopeChangedResponse, project: &str) -> String {
    let record = changed.record;
    let scope = changed.project_scope.join(", ");
    if changed.changed {
        format!("Added {project} to Record {record}; its Projects are {scope}")
    } else {
        format!("Record {record} already has {project}; nothing changed. Its Projects are {scope}")
    }
}
