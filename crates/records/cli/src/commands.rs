//! The command tree and what each command does.
mod checkout;
mod help;
mod notes;
mod projects;
mod workspaces;

pub(crate) use help::recursive as recursive_help;

use crate::{
    Caller,
    daemon::{ContractArgs, DaemonArgs},
    failure::Failure,
    requests::{
        completion_notice, render_record, render_record_comments, render_record_list,
        render_record_opened, render_record_updates, request_add_record_comment,
        request_delete_record_comment, request_done_record, request_edit_record,
        request_list_records, request_open_grilling_under_wayfinder, request_open_initiative,
        request_open_record, request_open_spec, request_open_task, request_open_task_under_spec,
        request_open_task_under_wayfinder, request_open_wayfinder, request_ready_records,
        request_record_comments, request_record_updates, request_relate_record,
        request_reopen_record, request_show_record, request_start_record, request_unrelate_record,
    },
};
use clap::{Args, Parser, Subcommand};
use forge_records_rpc::ScopeFilter;
use serde_json::json;
use std::io::Read;

#[derive(Debug, Parser)]
#[command(
    name = "forge-records",
    about = "Records the work of Workspaces: Specs, Tasks and the other Records, through the forge-records daemon.",
    after_long_help = "A Record, Check or Finding is found by its id from any folder; commands that name one take no --workspace, and a Record opened under a parent takes its Workspace. Commands that open a Record by scope, list Records or manage Projects choose a Workspace on this side, before calling the daemon: --workspace, else the Workspace of a qualified Project Reference <workspace>/<slug>, else the nearest .forge-records Workspace Marker at or above the current directory (see forge-records workspace link). --workspace and a Project Reference that disagree are refused; a marker always gives way. Selection is routing, not authentication."
)]
pub(crate) struct Cli {
    /// Print the result, or the failure, as one JSON object on standard output
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// The Workspace Id to open Records by scope, list them or manage Projects in; overrides the
    /// Workspace Marker's. Refused by commands that name a Record by id.
    #[arg(long, global = true)]
    pub(crate) workspace: Option<String>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Register Workspaces by id, and link folders to them with Workspace Markers.
    Workspace(workspaces::WorkspaceArgs),
    /// Manage the selected Workspace's Projects: Slugs with optional Remote URLs.
    Project(projects::ProjectArgs),
    /// Show the selected Workspace, where it was chosen from, and its Projects.
    Here,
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
    /// Record or clear where a Task's work happens: a Machine and a folder on it.
    Checkout(checkout::CheckoutArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum InitiativeCommand {
    /// Open an Initiative in one or more Projects, or --no-projects.
    Open(OpenScopedArgs),
}
#[derive(Args, Debug)]
#[allow(clippy::struct_excessive_bools)] // Independent workflow and output switches, not state.
pub(crate) struct ReadyRecordsArgs {
    #[command(flatten)]
    scope: ScopeFilterArgs,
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
    /// Open a Wayfinder in one or more Projects of the selected Workspace, or --no-projects.
    Open(OpenScopedArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum GrillingCommand {
    /// Open a Grilling beneath a Wayfinder, inheriting or selecting its Project Scope.
    Open(OpenGrillingUnderWayfinderArgs),
}
#[derive(Debug, Subcommand)]
pub(crate) enum TaskCommand {
    /// Open a standalone Task in one Project, or --no-projects.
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
    /// Open a generic Record in one or more Projects, or --no-projects.
    Open(OpenScopedArgs),
    /// Show a Record.
    Show(RecordIdArgs),
    /// List Records, optionally by Project Scope, status and Record Type.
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
/// The optional filter by Project Scope that listings share.
#[derive(Args, Debug)]
#[group(multiple = false)]
pub(crate) struct ScopeFilterArgs {
    /// Restrict results to Records whose Project Scope includes this Project.
    #[arg(long, value_name = "SLUG")]
    project: Option<String>,
    /// Restrict results to Projectless Records, whose Project Scope is empty.
    #[arg(long)]
    no_projects: bool,
}
impl ScopeFilterArgs {
    fn into_filter(self) -> Option<ScopeFilter> {
        match self.project {
            Some(project) => Some(ScopeFilter::Project(project)),
            None => self.no_projects.then_some(ScopeFilter::NoProjects),
        }
    }
}
#[derive(Args, Debug)]
pub(crate) struct ListRecordsArgs {
    #[command(flatten)]
    scope: ScopeFilterArgs,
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
#[command(group(clap::ArgGroup::new("scope").required(true).args(["project", "no_projects"])))]
pub(crate) struct OpenTaskArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// The standalone Task's one Project, immutable once opened.
    #[arg(long, value_name = "SLUG")]
    project: Option<String>,
    /// Explicitly select no Project.
    #[arg(long = "no-projects")]
    no_projects: bool,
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
/// What opens a Record with any number of Projects: a generic Record, a Wayfinder, an Initiative.
#[derive(Args, Debug)]
#[command(group(clap::ArgGroup::new("scope").required(true).args(["project", "no_projects"])))]
pub(crate) struct OpenScopedArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
    /// A Project in the Record's immutable Project Scope. Repeat for several.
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
pub(crate) async fn run(command: Command, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match command {
        Command::Workspace(args) => workspaces::run(args, caller).await,
        Command::Project(args) => projects::run(args, caller).await,
        Command::Here => workspaces::here(caller).await,
        Command::Record { command } => run_record(command, caller).await,
        Command::Ready(args) => ready_records(args, caller).await,
        Command::Initiative {
            command: InitiativeCommand::Open(args),
        } => {
            let body = read_body(args.body)?;
            let record = request_open_initiative(
                &caller.endpoint_for(&args.project)?,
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
                &caller.endpoint_for(&[&args.project])?,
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
                &caller.endpoint_for(&args.project)?,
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
                &caller.by_id()?,
                &body,
                args.wayfinder,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        Command::Task { command } => open_task(command, caller).await,
        Command::Checkout(args) => checkout::run(args, caller).await,
        // Run before, outside this runtime.
        Command::Daemon(_) | Command::Contract(_) => {
            Err(Failure::unknown("this command is not run here."))
        }
    }
}

async fn open_task(command: TaskCommand, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let record = match command {
        TaskCommand::Open(args) => {
            let body = read_body(args.body)?;
            let endpoint = caller.endpoint_for(args.project.as_slice())?;
            request_open_task(&endpoint, &body, args.project, args.generated_by_ids).await?
        }
        TaskCommand::UnderSpec(args) => {
            let body = read_body(args.body)?;
            request_open_task_under_spec(&caller.by_id()?, &body, args.spec, args.generated_by_ids)
                .await?
        }
        TaskCommand::UnderWayfinder(args) => {
            let body = read_body(args.body)?;
            request_open_task_under_wayfinder(
                &caller.by_id()?,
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
                &caller.endpoint_for(&args.project)?,
                &body,
                args.project,
                args.generated_by_ids,
            )
            .await?;
            opened(&record, caller)
        }
        RecordCommand::List(args) => {
            let status = args.status.map(|status| status.replace('-', "_"));
            let records = request_list_records(
                &caller.endpoint_for(args.scope.project.as_slice())?,
                args.scope.into_filter(),
                status,
                args.record_type,
            )
            .await?;
            caller.show(&records, || render_record_list(&records))
        }
        RecordCommand::Show(args) => {
            let record = request_show_record(&caller.by_id()?, args.id).await?;
            shown(&record, caller)
        }
        RecordCommand::Edit(args) => {
            let record = request_edit_record(&caller.by_id()?, args.id, &args.body).await?;
            shown(&record, caller)
        }
        RecordCommand::Start(args) => {
            let record = request_start_record(&caller.by_id()?, args.id).await?;
            shown(&record, caller)
        }
        RecordCommand::Done(args) => {
            let record = request_done_record(&caller.by_id()?, args.id, args.message).await?;
            shown(&record, caller)?;
            // One line about open Findings or failing Checks; stderr keeps JSON parseable.
            if let Some(line) = completion_notice(&record) {
                caller.notice(&line)?;
            }
            Ok(())
        }
        RecordCommand::Reopen(args) => {
            let record = request_reopen_record(&caller.by_id()?, args.id, args.message).await?;
            shown(&record, caller)
        }
        RecordCommand::Relate(args) => {
            let record =
                request_relate_record(&caller.by_id()?, args.from_id, args.to_id, args.kind)
                    .await?;
            shown(&record, caller)
        }
        RecordCommand::Unrelate(args) => {
            let record =
                request_unrelate_record(&caller.by_id()?, args.from_id, args.to_id, args.kind)
                    .await?;
            shown(&record, caller)
        }
        RecordCommand::Comment(args) => {
            let comment =
                request_add_record_comment(&caller.by_id()?, args.id, &args.message, args.author)
                    .await?;
            caller.show(&comment, || format!("Added Comment {}", comment.id))
        }
        RecordCommand::CommentDelete(args) => {
            request_delete_record_comment(&caller.by_id()?, args.record_id, args.comment_id)
                .await?;
            caller.show(
                &json!({"record_id": args.record_id, "comment_id": args.comment_id, "deleted": true}),
                || format!("Deleted Comment {}", args.comment_id),
            )
        }
        RecordCommand::Comments(args) => {
            let comments = request_record_comments(&caller.by_id()?, args.id).await?;
            caller.show(&comments, || render_record_comments(&comments))
        }
        RecordCommand::Updates(args) => {
            let updates = request_record_updates(&caller.by_id()?, args.id).await?;
            caller.show(&updates, || render_record_updates(&updates))
        }
    }
}

async fn ready_records(args: ReadyRecordsArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let response = request_ready_records(
        &caller.endpoint_for(args.scope.project.as_slice())?,
        args.scope.into_filter(),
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

    /// Where a line of a document sits: in running text, in a `sh` block, or in another block.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Fence {
        Outside,
        Shell,
        Other,
    }

    impl Fence {
        /// The state after a line that opens or closes a block with `language`.
        fn toggled(self, language: &str) -> Self {
            match self {
                Self::Outside if language.trim() == "sh" => Self::Shell,
                Self::Outside => Self::Other,
                Self::Shell | Self::Other => Self::Outside,
            }
        }
    }

    /// A command as a document has it.
    #[derive(Debug, Eq, PartialEq)]
    struct Example {
        line: usize,
        words: Vec<String>,
    }

    /// The program whose commands are checked here.
    const PROGRAM: &str = "forge-records";

    // These fixtures are parsed only: never invoke main, handlers, or a daemon.
    /// Finds the `forge-records` commands of a document: the lines of its `sh` blocks, and code in
    /// its text, that begin with the program's name (or `cargo run -p forge-records --`). Lines of
    /// other programs, and the bodies of quoted heredocs, are skipped before anything else is
    /// checked, so a document may hold other Tools' commands or none of this one. In running text
    /// a word such as `<id>` stands for a value and is read as `1`; on a fenced line it is refused.
    fn skill_examples(document: &str) -> Result<Vec<Example>, String> {
        let mut fence = Fence::Outside;
        let mut heredoc: Option<String> = None;
        let mut examples = Vec::new();
        for (index, text) in document.lines().enumerate() {
            let line = index + 1;
            let at = |wrong: &str| format!("line {line}: {wrong}: {text}");
            let trimmed = text.trim();
            if let Some(end) = &heredoc {
                if trimmed == end {
                    heredoc = None;
                } else if trimmed.starts_with("```") {
                    return Err(at("a heredoc without its end"));
                }
                continue;
            }
            if let Some(language) = trimmed.strip_prefix("```") {
                fence = fence.toggled(language);
                continue;
            }
            match fence {
                Fence::Shell => {
                    let (command, end) = match trimmed.split_once(" <<") {
                        Some((command, end)) => (command, Some(end.trim_start_matches('-'))),
                        None => (trimmed, None),
                    };
                    let own = own_command(command);
                    if let Some(end) = end {
                        let quoted = end
                            .strip_prefix('\'')
                            .and_then(|end| end.strip_suffix('\''));
                        heredoc = Some(match quoted {
                            Some(end) => end.to_owned(),
                            None if own => return Err(at("a heredoc not quoted")),
                            None => end.to_owned(),
                        });
                    }
                    if command.is_empty() || command.starts_with('#') {
                        continue;
                    }
                    if own {
                        let words =
                            arguments(command).ok_or_else(|| at("invalid shell quoting"))?;
                        if words.iter().any(|word| is_placeholder(word)) {
                            return Err(at("a placeholder on a fenced line"));
                        }
                        examples.push(Example { line, words });
                    } else if hides_a_command(command) {
                        return Err(at("a command hidden behind another"));
                    }
                }
                Fence::Other => {}
                Fence::Outside => {
                    if !text.matches('`').count().is_multiple_of(2) {
                        return Err(at("code that goes on to the next line"));
                    }
                    for code in text.split('`').skip(1).step_by(2) {
                        // The program's bare name in running text is a name, not a command.
                        if own_command(code) && code.trim() != PROGRAM {
                            let words =
                                arguments(code).ok_or_else(|| at("invalid shell quoting"))?;
                            let words = words
                                .into_iter()
                                .map(|word| {
                                    if is_placeholder(&word) {
                                        "1".to_owned()
                                    } else {
                                        word
                                    }
                                })
                                .collect();
                            examples.push(Example { line, words });
                        } else if hides_a_command(code) {
                            return Err(at("a command hidden behind another"));
                        }
                    }
                }
            }
        }
        if fence != Fence::Outside || heredoc.is_some() {
            return Err("a block without its end".into());
        }
        Ok(examples)
    }

    /// The prefix that runs this program from a source checkout.
    const CARGO_RUN: [&str; 5] = ["cargo", "run", "-p", PROGRAM, "--"];

    fn own_command(line: &str) -> bool {
        line.split_whitespace().next() == Some(PROGRAM)
            || line.split_whitespace().take(CARGO_RUN.len()).eq(CARGO_RUN)
    }

    /// The words of a command, with `cargo run -p forge-records --` read as `forge-records`.
    /// The line may hold nothing for the shell to change but plain single quotes, so a `$`, a
    /// backtick, a double quote or a backslash is refused, as the forge-workspaces test does.
    fn arguments(line: &str) -> Option<Vec<String>> {
        let words = plain_words(line)?;
        Some(
            if words
                .iter()
                .map(String::as_str)
                .take(CARGO_RUN.len())
                .eq(CARGO_RUN)
            {
                std::iter::once(PROGRAM.to_owned())
                    .chain(words.into_iter().skip(CARGO_RUN.len()))
                    .collect()
            } else {
                words
            },
        )
    }

    /// Splits a line into words at whitespace, keeping what single quotes hold as one word.
    /// `None` when a quote is unclosed or a word outside quotes holds a character the shell
    /// would change. A word such as `<id>` is kept, for the caller to judge.
    fn plain_words(line: &str) -> Option<Vec<String>> {
        if !line.matches('\'').count().is_multiple_of(2) {
            return None;
        }
        let mut words = Vec::new();
        for (index, part) in line.split('\'').enumerate() {
            if index % 2 == 1 {
                words.push(part.to_owned());
                continue;
            }
            for word in part.split_whitespace() {
                if !is_placeholder(word)
                    && word.contains(['"', '\\', '$', '`', ';', '|', '&', '<', '>', '*', '('])
                {
                    return None;
                }
                words.push(word.to_owned());
            }
        }
        (!words.is_empty()).then_some(words)
    }

    /// Whether a line of another program runs this one after `&&`, `||`, `|` or `;`.
    fn hides_a_command(line: &str) -> bool {
        line.split(['&', '|', ';'])
            .skip(1)
            .any(|part| part.split_whitespace().next() == Some(PROGRAM))
    }

    /// A word such as `<id>`, which running text uses for a value.
    fn is_placeholder(word: &str) -> bool {
        word.strip_prefix('<')
            .and_then(|word| word.strip_suffix('>'))
            .is_some_and(|name| {
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            })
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

    /// This Tool's README, by its path from the repository's root.
    const README: (&str, &str) = ("crates/records/README.md", include_str!("../../README.md"));

    /// Every Markdown file of every skill in the repository's `skills` folder, by its path from
    /// the repository's root. Read when the test runs, so a skill added or deleted needs no
    /// change here.
    fn skill_documents() -> Vec<(String, String)> {
        let skills = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../skills");
        let mut documents = Vec::new();
        for skill in std::fs::read_dir(&skills).expect("the skills folder") {
            let skill = skill.expect("a skill").path();
            if !skill.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(&skill).expect("a skill folder") {
                let file = file.expect("a skill file").path();
                if file.extension().is_some_and(|extension| extension == "md") {
                    let name = file.strip_prefix(&skills).expect("inside skills").display();
                    let text = std::fs::read_to_string(&file).expect("a Markdown file");
                    documents.push((format!("skills/{name}"), text));
                }
            }
        }
        documents.sort();
        documents
    }

    fn parses(args: &[String]) -> Result<(), String> {
        if let Some(result) = super::help::recursive(args) {
            return result.map(drop).map_err(|error| error.to_string());
        }
        match Cli::try_parse_from(args) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == clap::error::ErrorKind::DisplayHelp => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    #[test]
    fn documented_skill_commands_parse_without_execution() {
        let mut documents = skill_documents();
        assert!(
            documents
                .iter()
                .any(|(name, _)| name == "skills/forge-records/SKILL.md"),
            "no forge-records skill"
        );
        documents.push((README.0.to_owned(), README.1.to_owned()));
        for (name, document) in &documents {
            for Example { line, words: args } in skill_examples(document).expect(name) {
                parses(&args).unwrap_or_else(|error| panic!("{name}:{line}: {error}"));
            }
        }
    }

    /// The skill shows an agent every command of the composed workflow and of claiming a Task.
    #[test]
    fn the_skill_shows_the_agent_its_commands() {
        let skill = skill_documents()
            .into_iter()
            .find(|(name, _)| name == "skills/forge-records/SKILL.md")
            .expect("no forge-records skill")
            .1;
        let shown: std::collections::BTreeSet<String> = skill_examples(&skill)
            .unwrap()
            .into_iter()
            .map(|Example { words, .. }| {
                words[1..]
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        for command in [
            "here --json",
            "record show",
            "record start",
            "record comment",
            "record done",
            "ready --project",
            "checkout set",
            "checkout clear",
            "record check",
            "record finding",
        ] {
            assert!(shown.contains(command), "{command} in {shown:?}");
        }
    }

    #[test]
    fn a_broken_documented_command_does_not_parse() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!(parses(&words("forge-records record start")).is_err());
        assert!(parses(&words("forge-records ready --status open")).is_err());
        assert!(parses(&words("forge-records record nonsense")).is_err());
        assert!(parses(&words("forge-records help record --all")).is_ok());
        assert!(parses(&words("forge-records record --help")).is_ok());
        assert!(parses(&words("forge-records checkout set 44 /tmp")).is_ok());
    }

    #[test]
    fn workspace_contract_is_visible_in_generated_help() {
        use clap::CommandFactory;
        let mut command = Cli::command();
        let help = command.render_long_help().to_string();
        for required in [
            "--workspace, else",
            ".forge-records Workspace Marker",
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
        for required in [
            "Workspace Id and nothing else",
            "never change",
            "Markers never nest",
            "never touches files",
        ] {
            assert!(help.contains(required), "missing {required}: {help}");
        }
    }

    #[test]
    fn documented_skill_extractor_preserves_arguments_and_rejects_bad_fixtures() {
        let examples =
            skill_examples("```sh\nforge-records record comment 42 --message 'two words'\n```")
                .unwrap();
        assert_eq!(examples[0].words.last().unwrap(), "two words");
        for document in [
            "```sh\nforge-records here",
            "```sh\nforge-records record comment 42 --message 'unclosed\n```",
            "```sh\nforge-records task open --body - <<EOF\n# Body\nEOF\n```",
            "```sh\ncd /tmp && forge-records here\n```",
            "```sh\nforge-records record start <id>\n```",
            "Run `forge-records\nhere`.",
            "```sh\nforge-records record comment 42 --message \"two words\"\n```",
            "```sh\nforge-records record show $ID\n```",
            "```sh\nforge-records record show `id`\n```",
            "```sh\nforge-records record comment 42 --message it\\'s\n```",
            "Run `forge-records record show $ID`.",
        ] {
            assert!(skill_examples(document).is_err(), "{document}");
        }
        let examples = skill_examples("```sh\nforge-records nonexistent\n```").unwrap();
        assert!(Cli::try_parse_from(&examples[0].words).is_err());
    }

    #[test]
    fn documented_skill_extractor_skips_other_programs_and_reads_running_text() {
        let examples = skill_examples(
            "Claim it with `forge-records record start <id>`, then `git status`.\n\
             ```sh\n\
             cd /home/a/projects/factory\n\
             forge-workspaces worktree create forge 44 --branch task/44 --base main --json\n\
             forge-records task open --project forge --body - <<'EOF'\n\
             # forge-records nonsense in a heredoc\n\
             EOF\n\
             git push <<'END'\n\
             forge-records nonsense in another program's heredoc\n\
             END\n\
             # forge-records nonsense in a comment\n\
             cargo run -p forge-records -- here\n\
             ```\n\
             ```text\n\
             forge-records nonsense in another language\n\
             ```\n\
             - indented:\n\
             \n  ```sh\n  forge-records ready\n  ```\n",
        )
        .unwrap();
        let examples: Vec<(usize, String)> = examples
            .into_iter()
            .map(|Example { line, words }| (line, words.join("+")))
            .collect();
        assert_eq!(
            examples,
            [
                (1, "forge-records+record+start+1".to_owned()),
                (
                    5,
                    "forge-records+task+open+--project+forge+--body+-".to_owned()
                ),
                (12, "forge-records+here".to_owned()),
                (20, "forge-records+ready".to_owned()),
            ]
        );
        assert_eq!(
            skill_examples("# Spec\n\n```sh\nforge here\n```\n"),
            Ok(vec![])
        );
        assert_eq!(
            skill_examples("The program is `forge-records`.\n"),
            Ok(vec![])
        );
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

        let cli = Cli::try_parse_from(["forge", "task", "open", "--body", "Task", "--no-projects"])
            .unwrap();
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
        assert_eq!(args.scope.project.as_deref(), Some("alpha"));
        assert_eq!(args.status.as_deref(), Some("in-progress"));
        assert_eq!(args.record_type.as_deref(), Some("spec"));
        assert!(Cli::try_parse_from(["forge", "record", "list", "--type", "invalid"]).is_err());
    }
}
