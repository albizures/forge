//! `forge-records record project`: which Projects a Record concerns, changed after it opened.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{ProjectScopeChangedResponse, RecordApiClient, RecordProjectRequest};

#[derive(Debug, Args)]
#[command(
    after_long_help = "These commands change one Record's Project Scope. To register a Project on the board or remove it from there, use forge-records project add or project remove. Only the named Record changes: its children keep their scopes, and new ones take its present scope by default. A Done Record takes no change until it is reopened, and a Record opened with --no-projects never gains a Project, just as no other Record loses its last one. Every change is in the Update Log."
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
    /// waits for through a pair with scope = "within", lacks the Project. The message then lists
    /// what to do first, or, if nothing would help, to open another Record.
    Add(ProjectChange),
    /// Remove one Project from a Record's Project Scope, to undo a mistaken addition.
    ///
    /// Refused for the Record's only Project, and while a child, or a Record waiting for this one
    /// through a pair with scope = "within", has the Project, even a Done one.
    Remove(ProjectChange),
}

#[derive(Debug, Args)]
struct ProjectChange {
    /// The Record's id.
    #[arg(value_name = "ID")]
    record: u64,
    /// The Project's id, as `forge-records project list` shows it.
    #[arg(value_name = "PROJECT_ID")]
    project: String,
}

impl ProjectChange {
    fn request(&self) -> RecordProjectRequest {
        RecordProjectRequest {
            record: self.record,
            project: self.project.clone(),
        }
    }
}

pub(super) async fn run(args: RecordProjectArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match args.command {
        RecordProjectCommand::Add(change) => {
            let changed = answer(caller.client()?.project_add(change.request()))
                .await
                .map_err(|failure| failure.hint_reopen(change.record))?;
            caller.show(&changed, || render_added(&changed, &change.project))
        }
        RecordProjectCommand::Remove(change) => {
            let changed = answer(caller.client()?.project_remove(change.request()))
                .await
                .map_err(|failure| failure.hint_reopen(change.record))?;
            caller.show(&changed, || {
                let scope = changed.project_scope.join(", ");
                format!(
                    "Removed {} from {} {}; its Projects are {scope}",
                    change.project, changed.record_type, changed.record
                )
            })
        }
    }
}

fn render_added(changed: &ProjectScopeChangedResponse, project: &str) -> String {
    let record = format!("{} {}", changed.record_type, changed.record);
    let scope = changed.project_scope.join(", ");
    if changed.changed {
        format!("Added {project} to {record}; its Projects are {scope}")
    } else {
        format!("{record} already has {project}; nothing changed. Its Projects are {scope}")
    }
}
