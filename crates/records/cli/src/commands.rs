//! The command tree and what each command does.
mod help;
mod notes;
mod project_selection;
mod workspaces;

pub(crate) use help::recursive as recursive_help;

use crate::{
    Caller,
    daemon::{ContractArgs, DaemonArgs},
    failure::Failure,
    requests::{
        completion_notice, render_project_here, render_project_registered, render_record,
        render_record_comments, render_record_list, render_record_opened, render_record_updates,
        request_add_record_comment, request_delete_record_comment, request_done_record,
        request_edit_record, request_list_records, request_open_grilling_under_wayfinder,
        request_open_initiative, request_open_record, request_open_spec, request_open_task,
        request_open_task_under_spec, request_open_task_under_wayfinder, request_open_wayfinder,
        request_ready_records, request_record_comments, request_record_updates,
        request_register_project_selected, request_relate_record, request_reopen_record,
        request_select_project, request_show_record, request_start_record, request_unrelate_record,
    },
};
use clap::{Args, Parser, Subcommand};
use serde_json::json;
use std::io::Read;

#[derive(Debug, Parser)]
#[command(
    name = "forge-records",
    about = "Records the work of Workspaces: Specs, Tasks and the other Records, through the forge-records daemon.",
    after_long_help = "Workspace selection is routing, not authentication or OS isolation. Use --workspace or canonical client cwd; there is no saved default. Qualified Project references use <workspace>/<slug>; conflicting explicit selectors fail."
)]
pub(crate) struct Cli {
    /// Print the result, or the failure, as one JSON object on standard output
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// Explicit Workspace ID; overrides cwd inference. No saved default.
    #[arg(long, global = true)]
    pub(crate) workspace: Option<String>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Manage filesystem Workspace registrations and selection.
    Workspace(workspaces::WorkspaceArgs),
    /// Register a main Git checkout within its Workspace (origin remote required).
    Add {
        #[command(subcommand)]
        command: AddCommand,
    },
    /// Select an explicit Project, otherwise the deepest containing Project root.
    Here {
        #[arg(long)]
        project: Option<String>,
    },
    /// Run the daemon, or show which one runs
    Daemon(DaemonArgs),
    /// The Tool Contract's commands, for forgeup
    Contract(ContractArgs),
    /// Manage generic Records.
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
    /// List workflow-ready work in the selected Workspace (no dispatch setup required).
    Ready(ReadyRecordsArgs),
    /// Manage Workspace-owned Initiatives.
    Initiative {
        #[command(subcommand)]
        command: InitiativeCommand,
    },
    /// Manage Specs.
    Spec {
        #[command(subcommand)]
        command: SpecCommand,
    },
    /// Manage Wayfinders.
    Wayfinder {
        #[command(subcommand)]
        command: WayfinderCommand,
    },
    /// Manage Grillings.
    Grilling {
        #[command(subcommand)]
        command: GrillingCommand,
    },
    /// Manage Tasks.
    Task {
        #[command(subcommand)]
        command: TaskCommand,
    },
}
#[derive(Debug, Subcommand)]
pub(crate) enum AddCommand {
    Project { folder: String, slug: String },
}
#[derive(Debug, Subcommand)]
pub(crate) enum InitiativeCommand {
    /// Open an Initiative; Project scope may be empty or contain several Projects.
    Open(OpenWayfinderArgs),
}
#[derive(Args, Debug)]
#[allow(clippy::struct_excessive_bools)] // Independent workflow and output switches, not state.
pub(crate) struct ReadyRecordsArgs {
    #[arg(long)]
    planning: bool,
    #[arg(long)]
    include_hitl: bool,
    #[arg(long)]
    blocked: bool,
}
#[derive(Debug, Subcommand)]
pub(crate) enum SpecCommand {
    /// Open a Spec with exactly one Project.
    Open(OpenSpecArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum WayfinderCommand {
    /// Open a Wayfinder with zero or more Projects in the selected Workspace.
    Open(OpenWayfinderArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum GrillingCommand {
    /// Open a Grilling beneath a Wayfinder, inheriting or selecting its Project Scope.
    Open(OpenGrillingUnderWayfinderArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum TaskCommand {
    /// Open a standalone Task with zero or one Project.
    Open(OpenTaskArgs),
    /// Open a Task beneath a Spec, inheriting the Spec's Project Scope.
    UnderSpec(OpenTaskUnderSpecArgs),
    /// Open a Task beneath a Wayfinder, selecting one scoped Project.
    UnderWayfinder(OpenTaskUnderWayfinderArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum RecordCommand {
    /// Optional Finding notes on any Record: problems, Open or Resolved. They refuse nothing.
    Finding {
        #[command(subcommand)]
        command: notes::FindingCommand,
    },
    /// Optional Check notes on any Record: named pass or fail judgements. They refuse nothing.
    Check {
        #[command(subcommand)]
        command: notes::CheckCommand,
    },
    /// Open a Record with an explicit Project Scope. Use --no-projects for an empty scope.
    Open(OpenRecordArgs),
    /// Show a Record.
    Show(RecordIdArgs),
    /// List Records by optional Project Scope membership and status.
    List(ListRecordsArgs),
    /// Edit a non-Done Record Body.
    Edit(EditRecordArgs),
    /// Start an Open Record. Refused while a direct prerequisite is unfinished or its parent Spec is Open.
    Start(RecordIdArgs),
    /// Complete an Open or In Progress Record. Refused while a child is unfinished.
    Done(DoneRecordArgs),
    /// Return an In Progress or Done Record to Open, clearing its resolution into the Update Log.
    Reopen(ReopenRecordArgs),
    /// Link Records with child-of, waits-for, generated-by, or initiative membership.
    Relate(RelationshipArgs),
    /// Remove a child-of, waits-for, generated-by, or initiative Relationship.
    Unrelate(RelationshipArgs),
    /// Add an immutable Comment to a Record.
    Comment(AddRecordCommentArgs),
    #[command(hide = true)]
    CommentDelete(DeleteRecordCommentArgs),
    /// List current Record Comments newest first.
    Comments(RecordIdArgs),
    /// List a Record's Forge-authored Update Log newest first.
    Updates(RecordIdArgs),
}
#[derive(Args, Debug)]
pub(crate) struct ListRecordsArgs {
    /// Restrict results to Records whose Project Scope includes this Project.
    #[arg(long, value_name = "SLUG")]
    project: Option<String>,
    /// Restrict results to open, in-progress, or done Records.
    #[arg(long, value_parser = ["open", "in-progress", "done"])]
    status: Option<String>,
    /// Restrict results to a Record Type.
    #[arg(long = "type", value_parser = ["generic", "spec", "task", "wayfinder", "grilling", "initiative"])]
    record_type: Option<String>,
}
#[derive(Args, Debug)]
pub(crate) struct RecordIdArgs {
    id: u64,
}
#[derive(Args, Debug)]
pub(crate) struct AddRecordCommentArgs {
    id: u64,
    #[arg(long)]
    message: String,
    #[arg(long)]
    author: Option<String>,
}
#[derive(Args, Debug)]
pub(crate) struct DeleteRecordCommentArgs {
    record_id: u64,
    comment_id: u64,
}
#[derive(Args, Debug)]
pub(crate) struct EditRecordArgs {
    id: u64,
    #[arg(long)]
    body: String,
}
#[derive(Args, Debug)]
pub(crate) struct ReopenRecordArgs {
    id: u64,
    /// Why the Record goes back to Open.
    #[arg(long)]
    message: String,
}
#[derive(Args, Debug)]
pub(crate) struct DoneRecordArgs {
    id: u64,
    /// Completion Resolution. Required from Open, optional from In Progress.
    #[arg(long)]
    message: Option<String>,
}
fn parse_relationship_kind(kind: &str) -> Result<String, String> {
    match kind {
        "child-of" | "waits-for" | "generated-by" | "initiative" => Ok(kind.into()),
        "builds-on" | "depends-on" | "ordering-only-depends-on" => Err(format!(
            "{kind} is no longer a Relationship kind; use waits-for"
        )),
        _ => {
            Err("relationship kind must be child-of, waits-for, generated-by, or initiative".into())
        }
    }
}

#[derive(Args, Debug)]
pub(crate) struct RelationshipArgs {
    from_id: u64,
    /// child-of, waits-for (the only prerequisite link), generated-by, or initiative.
    #[arg(long, value_parser = parse_relationship_kind)]
    kind: String,
    #[arg(long = "to")]
    to_id: u64,
}
#[derive(Args, Debug)]
pub(crate) struct OpenSpecArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// The Spec's required Project.
    #[arg(long, value_name = "SLUG")]
    project: String,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}
#[derive(Args, Debug)]
pub(crate) struct OpenWayfinderArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// A Project in the Wayfinder's immutable Project Scope.
    #[arg(long = "project", value_name = "SLUG")]
    project: Vec<String>,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}
#[derive(Args, Debug)]
pub(crate) struct OpenTaskArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// The standalone Task's optional Project.
    #[arg(long, value_name = "SLUG")]
    project: Option<String>,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}
#[derive(Args, Debug)]
pub(crate) struct OpenTaskUnderSpecArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// The parent Spec's ID.
    #[arg(long)]
    spec: u64,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}
#[derive(Args, Debug)]
pub(crate) struct OpenGrillingUnderWayfinderArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// The parent Wayfinder's ID.
    #[arg(long)]
    wayfinder: u64,
    /// A Project in the Grilling's scope. Omit to inherit the whole Wayfinder scope.
    #[arg(long = "project", value_name = "SLUG")]
    project: Option<Vec<String>>,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}
#[derive(Args, Debug)]
pub(crate) struct OpenTaskUnderWayfinderArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// The parent Wayfinder's ID.
    #[arg(long)]
    wayfinder: u64,
    /// The selected Project; inferred only for a single-Project Wayfinder.
    #[arg(long, value_name = "SLUG")]
    project: Option<String>,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}
#[derive(Args, Debug)]
#[command(group(clap::ArgGroup::new("scope").required(true).args(["project", "no_projects"])))]
pub(crate) struct OpenRecordArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// A Project in the Record's immutable Project Scope.
    #[arg(long = "project", value_name = "SLUG")]
    project: Vec<String>,
    /// Explicitly select no Projects.
    #[arg(long = "no-projects")]
    no_projects: bool,
    /// Record that generated this Record. Repeat for multiple generators.
    #[arg(long = "generated-by", value_name = "ID")]
    generated_by_ids: Vec<u64>,
}

/// Runs a command that talks to the daemon.
pub(crate) async fn run(mut command: Command, caller: &mut Caller<'_>) -> Result<(), Failure> {
    project_selection::qualify(&mut command, caller).await?;
    match command {
        Command::Workspace(args) => workspaces::run(args, caller).await,
        Command::Add {
            command: AddCommand::Project { folder, slug },
        } => add_project(&folder, &slug, caller).await,
        Command::Here { project } => here(project, caller).await,
        Command::Record { command } => run_record(command, caller).await,
        Command::Ready(args) => ready_records(args, caller).await,
        Command::Initiative {
            command: InitiativeCommand::Open(args),
        } => {
            let body = read_body(args.body)?;
            let record = request_open_initiative(
                &caller.endpoint()?,
                &body,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        Command::Spec {
            command: SpecCommand::Open(args),
        } => {
            let body = read_body(args.body)?;
            let record = request_open_spec(
                &caller.endpoint()?,
                &body,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        Command::Wayfinder {
            command: WayfinderCommand::Open(args),
        } => {
            let body = read_body(args.body)?;
            let record = request_open_wayfinder(
                &caller.endpoint()?,
                &body,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        Command::Grilling {
            command: GrillingCommand::Open(args),
        } => {
            let body = read_body(args.body)?;
            let record = request_open_grilling_under_wayfinder(
                &caller.endpoint()?,
                &body,
                args.wayfinder,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        Command::Task { command } => open_task(command, caller).await,
        // Run before, outside this runtime.
        Command::Daemon(_) | Command::Contract(_) => {
            Err(Failure::unknown("this command is not run here."))
        }
    }
}

async fn open_task(command: TaskCommand, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let endpoint = caller.endpoint()?;
    let record = match command {
        TaskCommand::Open(args) => {
            let body = read_body(args.body)?;
            request_open_task(&endpoint, &body, args.project, args.generated_by_ids).await?
        }
        TaskCommand::UnderSpec(args) => {
            let body = read_body(args.body)?;
            request_open_task_under_spec(&endpoint, &body, args.spec, args.generated_by_ids).await?
        }
        TaskCommand::UnderWayfinder(args) => {
            let body = read_body(args.body)?;
            request_open_task_under_wayfinder(
                &endpoint,
                &body,
                args.wayfinder,
                args.project,
                args.generated_by_ids,
            )
            .await?
        }
    };
    opened(&record, caller)
}

async fn run_record(command: RecordCommand, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match command {
        RecordCommand::Finding { command } => notes::run_finding(command, caller).await,
        RecordCommand::Check { command } => notes::run_check(command, caller).await,
        RecordCommand::Open(args) => {
            let body = read_body(args.body)?;
            let record = request_open_record(
                &caller.endpoint()?,
                &body,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        RecordCommand::List(args) => {
            let status = args.status.map(|status| status.replace('-', "_"));
            let records =
                request_list_records(&caller.endpoint()?, args.project, status, args.record_type)
                    .await?;
            caller.show(&records, || render_record_list(&records))
        }
        RecordCommand::Show(args) => {
            let record = request_show_record(&caller.endpoint()?, args.id).await?;
            shown(&record, caller)
        }
        RecordCommand::Edit(args) => {
            let record = request_edit_record(&caller.endpoint()?, args.id, &args.body).await?;
            shown(&record, caller)
        }
        RecordCommand::Start(args) => {
            let record = request_start_record(&caller.endpoint()?, args.id).await?;
            shown(&record, caller)
        }
        RecordCommand::Done(args) => {
            let record = request_done_record(&caller.endpoint()?, args.id, args.message).await?;
            shown(&record, caller)?;
            // One line about open Findings or failing Checks; stderr keeps JSON parseable.
            if let Some(line) = completion_notice(&record) {
                caller.notice(&line)?;
            }
            Ok(())
        }
        RecordCommand::Reopen(args) => {
            let record = request_reopen_record(&caller.endpoint()?, args.id, args.message).await?;
            shown(&record, caller)
        }
        RecordCommand::Relate(args) => {
            let record =
                request_relate_record(&caller.endpoint()?, args.from_id, args.to_id, args.kind)
                    .await?;
            shown(&record, caller)
        }
        RecordCommand::Unrelate(args) => {
            let record =
                request_unrelate_record(&caller.endpoint()?, args.from_id, args.to_id, args.kind)
                    .await?;
            shown(&record, caller)
        }
        RecordCommand::Comment(args) => {
            let comment = request_add_record_comment(
                &caller.endpoint()?,
                args.id,
                &args.message,
                args.author,
            )
            .await?;
            caller.show(&comment, || format!("Added Comment {}", comment.id))
        }
        RecordCommand::CommentDelete(args) => {
            request_delete_record_comment(&caller.endpoint()?, args.record_id, args.comment_id)
                .await?;
            caller.show(
                &json!({"record_id": args.record_id, "comment_id": args.comment_id, "deleted": true}),
                || format!("Deleted Comment {}", args.comment_id),
            )
        }
        RecordCommand::Comments(args) => {
            let comments = request_record_comments(&caller.endpoint()?, args.id).await?;
            caller.show(&comments, || render_record_comments(&comments))
        }
        RecordCommand::Updates(args) => {
            let updates = request_record_updates(&caller.endpoint()?, args.id).await?;
            caller.show(&updates, || render_record_updates(&updates))
        }
    }
}

async fn here(project: Option<String>, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let folder = caller.cwd()?;
    let project = request_select_project(
        &caller.client()?,
        &folder,
        caller.workspace.clone(),
        project,
    )
    .await?;
    caller.show(&project, || render_project_here(&project))
}

async fn add_project(folder: &str, slug: &str, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let cwd = caller.cwd()?;
    let folder = std::path::Path::new(&cwd).join(folder);
    let project = request_register_project_selected(
        &caller.client()?,
        &folder.to_string_lossy(),
        slug,
        caller.workspace.clone(),
        cwd,
    )
    .await?;
    caller.show(&project, || render_project_registered(&project))
}

async fn ready_records(args: ReadyRecordsArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let response = request_ready_records(
        &caller.endpoint()?,
        args.planning,
        args.include_hitl,
        args.blocked,
    )
    .await?;
    caller.show(&response, || {
        response
            .records
            .iter()
            .map(|item| {
                format!(
                    "{} {} ({}){}{}",
                    item.record.record_type,
                    item.record.id,
                    item.record.status,
                    if item.blocked_by.is_empty() {
                        String::new()
                    } else {
                        format!(" blocked by {:?}", item.blocked_by)
                    },
                    item.open_parent_spec
                        .map_or_else(String::new, |spec| format!(
                            " waiting for Spec {spec} to start"
                        ))
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// `record comment delete` is the hidden `record comment-delete`.
pub(crate) fn normalize_comment_delete(mut arguments: Vec<String>) -> Vec<String> {
    for index in 0..arguments.len().saturating_sub(2) {
        if arguments[index..index + 3] == ["record", "comment", "delete"] {
            arguments[index + 1] = "comment-delete".into();
            arguments.remove(index + 2);
            break;
        }
    }
    arguments
}

fn shown(
    record: &forge_records_rpc::RecordResponse,
    caller: &mut Caller<'_>,
) -> Result<(), Failure> {
    caller.show(record, || render_record(record))
}

fn opened(
    record: &forge_records_rpc::RecordResponse,
    caller: &mut Caller<'_>,
) -> Result<(), Failure> {
    caller.show(record, || render_record_opened(record))
}

/// A body as given, or standard input for `-`.
fn read_body(body: String) -> Result<String, Failure> {
    if body != "-" {
        return Ok(body);
    }
    let mut contents = String::new();
    std::io::stdin()
        .read_to_string(&mut contents)
        .map_err(|error| {
            Failure::refused(
                "unreadable-body",
                format!("the body could not be read from standard input ({error})."),
            )
        })?;
    Ok(contents)
}

#[cfg(test)]
mod tests {
    use super::{Cli, Command, RecordCommand, SpecCommand, TaskCommand, WayfinderCommand};
    use clap::Parser;

    // These fixtures are parsed only: never invoke main, handlers, or a daemon.
    fn skill_examples(document: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
        let mut in_shell = false;
        let mut examples = Vec::new();
        for (index, line) in document.lines().enumerate() {
            let line = line.trim();
            if line == "```sh" {
                if in_shell {
                    return Err(format!("nested shell fence at line {}", index + 1));
                }
                in_shell = true;
                continue;
            }
            if line == "```" && in_shell {
                in_shell = false;
                continue;
            }
            if !in_shell || line.is_empty() {
                continue;
            }
            let words = shlex::split(line)
                .ok_or_else(|| format!("invalid shell quoting at line {}", index + 1))?;
            let prefix = ["cargo", "run", "-p", "forge-records", "--"];
            let args = if words
                .iter()
                .map(String::as_str)
                .take(prefix.len())
                .eq(prefix)
            {
                std::iter::once("forge-records".to_owned())
                    .chain(words.into_iter().skip(prefix.len()))
                    .collect()
            } else if words.first().is_some_and(|word| word == "forge-records") {
                words
            } else {
                return Err(format!(
                    "expected a forge-records command at line {}",
                    index + 1
                ));
            };
            examples.push((index + 1, args));
        }
        if in_shell || examples.is_empty() {
            return Err("unclosed shell fence or no examples".into());
        }
        Ok(examples)
    }

    #[test]
    fn removed_agent_and_dispatch_commands_are_rejected() {
        use clap::CommandFactory;
        for args in [
            vec!["forge", "dispatcher", "status"],
            vec!["forge", "dispatcher", "dispatch", "42"],
            vec!["forge", "dispatcher", "config", "get"],
            vec!["forge", "agent-profile", "preview", "profile.md"],
            vec!["forge", "agent-dispatch", "status"],
            vec!["forge", "task", "unstick", "42"],
            vec!["forge", "assignment", "bootstrap"],
            vec!["forge", "assignment", "request-review"],
            vec!["forge", "assignment", "start"],
            vec!["forge", "worktree", "list"],
            vec!["forge", "worktree", "create", "42", "--base", "main"],
            vec![
                "forge",
                "project",
                "setup-hook",
                "show",
                "--project",
                "alpha",
            ],
        ] {
            assert!(Cli::try_parse_from(&args).is_err(), "{args:?}");
        }
        let help = Cli::command().render_long_help().to_string();
        for removed in [
            "dispatcher",
            "agent-profile",
            "agent-dispatch",
            "Herdr",
            "assignment",
            "worktree",
            "Setup Hook",
        ] {
            assert!(!help.contains(removed), "stale {removed} in help");
        }
    }

    #[test]
    fn documented_skill_commands_parse_without_execution() {
        // The cutover's skill tickets list the new skill files here.
        let documents: [(&str, &str); 0] = [];
        for (name, document) in documents {
            for (line, args) in skill_examples(document).expect(name) {
                if let Some(result) = super::help::recursive(&args) {
                    result.unwrap_or_else(|error| panic!("{name}:{line}: {error}"));
                    continue;
                }
                if let Err(error) = Cli::try_parse_from(&args) {
                    assert!(
                        error.kind() == clap::error::ErrorKind::DisplayHelp,
                        "{name}:{line}: {error}"
                    );
                }
            }
        }
    }

    #[test]
    fn operator_guide_commands_parse_without_execution() {
        let documents = [
            ("README.md", include_str!("../../../../README.md")),
            (
                "workspaces.md",
                include_str!("../../../../docs/workspaces.md"),
            ),
            ("records.md", include_str!("../../../../docs/records.md")),
        ];
        for (name, document) in documents {
            let mut in_shell = false;
            let mut continued = String::new();
            let mut count = 0;
            for (index, line) in document.lines().enumerate() {
                let line = line.trim();
                if line == "```sh" {
                    in_shell = true;
                } else if line == "```" {
                    assert!(continued.is_empty(), "{name}: unfinished command");
                    in_shell = false;
                } else if in_shell && (line.starts_with("forge ") || !continued.is_empty()) {
                    if let Some(prefix) = line.strip_suffix('\\') {
                        continued.push_str(prefix);
                        continued.push(' ');
                        continue;
                    }
                    continued.push_str(line);
                    let args: Vec<String> = shlex::split(&continued)
                        .expect("valid shell quoting")
                        .into_iter()
                        .map(|arg| match arg.as_str() {
                            "<spec-id>" | "<task-id>" | "<record-id>" | "<check-id>" => "42".into(),
                            _ => arg,
                        })
                        .collect();
                    Cli::try_parse_from(&args)
                        .unwrap_or_else(|error| panic!("{name}:{}: {error}", index + 1));
                    continued.clear();
                    count += 1;
                }
            }
            assert!(
                !in_shell && count > 0,
                "{name}: missing/unfinished examples"
            );
        }
    }

    #[test]
    fn workspace_contract_is_visible_in_generated_help() {
        use clap::CommandFactory;
        let mut command = Cli::command();
        let help = command.render_long_help().to_string();
        for required in [
            "no saved default",
            "not authentication",
            "<workspace>/<slug>",
        ] {
            assert!(help.contains(required), "missing {required}: {help}");
        }
        let help = command
            .find_subcommand_mut("workspace")
            .unwrap()
            .render_long_help()
            .to_string();
        for required in ["canonical", "overlapping", "immutable", "never deletes"] {
            assert!(help.contains(required), "missing {required}: {help}");
        }
    }

    #[test]
    fn documented_skill_extractor_preserves_arguments_and_rejects_bad_fixtures() {
        let examples =
            skill_examples("```sh\nforge-records record comment 42 --message 'two words'\n```")
                .unwrap();
        assert_eq!(examples[0].1.last().unwrap(), "two words");
        for document in [
            "no examples",
            "```sh\nforge-records here",
            "```sh\nforge-records record comment 42 --message 'unclosed\n```",
            "```sh\nother command\n```",
        ] {
            assert!(skill_examples(document).is_err(), "{document}");
        }
        let examples = skill_examples("```sh\nforge-records nonexistent\n```").unwrap();
        assert!(Cli::try_parse_from(&examples[0].1).is_err());
    }

    #[test]
    fn record_updates_accepts_json_output() {
        let cli =
            Cli::try_parse_from(["forge-records", "record", "updates", "42", "--json"]).unwrap();
        assert!(cli.json);
        let Command::Record {
            command: RecordCommand::Updates(args),
        } = cli.command
        else {
            panic!("expected record updates command");
        };
        assert_eq!(args.id, 42);
    }

    #[test]
    fn typed_open_commands_require_their_valid_scope_or_parent_arguments() {
        let cli = Cli::try_parse_from([
            "forge",
            "spec",
            "open",
            "--body",
            "Spec",
            "--project",
            "alpha",
        ])
        .unwrap();
        let Command::Spec {
            command: SpecCommand::Open(args),
        } = cli.command
        else {
            panic!("expected spec open command");
        };
        assert_eq!(args.project, "alpha");

        let cli = Cli::try_parse_from([
            "forge",
            "wayfinder",
            "open",
            "--body",
            "Map",
            "--project",
            "alpha",
            "--project",
            "beta",
        ])
        .unwrap();
        let Command::Wayfinder {
            command: WayfinderCommand::Open(args),
        } = cli.command
        else {
            panic!("expected wayfinder open command");
        };
        assert_eq!(args.project, ["alpha", "beta"]);

        let cli = Cli::try_parse_from(["forge", "task", "open", "--body", "Task"]).unwrap();
        let Command::Task {
            command: TaskCommand::Open(args),
        } = cli.command
        else {
            panic!("expected task open command");
        };
        assert!(args.project.is_none());
        assert!(
            Cli::try_parse_from([
                "forge",
                "task",
                "open",
                "--body",
                "Task",
                "--project",
                "alpha",
                "--project",
                "beta",
            ])
            .is_err()
        );

        let cli = Cli::try_parse_from([
            "forge",
            "task",
            "under-spec",
            "--body",
            "Child",
            "--spec",
            "42",
        ])
        .unwrap();
        let Command::Task {
            command: TaskCommand::UnderSpec(args),
        } = cli.command
        else {
            panic!("expected task under-spec command");
        };
        assert_eq!(args.spec, 42);
        assert!(Cli::try_parse_from(["forge", "task", "under-spec", "--body", "Child"]).is_err());

        let cli = Cli::try_parse_from([
            "forge",
            "task",
            "under-wayfinder",
            "--body",
            "Child",
            "--wayfinder",
            "43",
            "--project",
            "alpha",
        ])
        .unwrap();
        let Command::Task {
            command: TaskCommand::UnderWayfinder(args),
        } = cli.command
        else {
            panic!("expected task under-wayfinder command");
        };
        assert_eq!(args.wayfinder, 43);
        assert_eq!(args.project.as_deref(), Some("alpha"));
    }

    #[test]
    fn record_list_accepts_one_project_and_a_public_status_name() {
        let cli = Cli::try_parse_from([
            "forge",
            "record",
            "list",
            "--project",
            "alpha",
            "--status",
            "in-progress",
            "--type",
            "spec",
            "--json",
        ])
        .unwrap();
        assert!(cli.json);
        let Command::Record {
            command: RecordCommand::List(args),
        } = cli.command
        else {
            panic!("expected record list command");
        };
        assert_eq!(args.project.as_deref(), Some("alpha"));
        assert_eq!(args.status.as_deref(), Some("in-progress"));
        assert_eq!(args.record_type.as_deref(), Some("spec"));
        assert!(Cli::try_parse_from(["forge", "record", "list", "--type", "invalid"]).is_err());
    }
}
