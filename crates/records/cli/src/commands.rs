//! The command tree and what each command does.
mod body;
mod checkout;
mod help;
mod notes;
mod project_scope;
mod projects;
mod scheme;

pub(crate) use help::recursive as recursive_help;

use self::body::BodyArgs;
use crate::{
    Caller,
    daemon::{ContractArgs, DaemonArgs},
    failure::Failure,
    requests::{
        completion_notice, render_record, render_record_comments, render_record_list,
        render_record_opened, render_record_updates, request_add_record_comment,
        request_delete_record_comment, request_done_record, request_edit_record,
        request_list_records, request_open_record, request_ready_records, request_record_comments,
        request_record_updates, request_relate_record, request_reopen_record, request_show_record,
        request_start_record, request_unrelate_record,
    },
};
use clap::{Args, Parser, Subcommand};
use forge_records_rpc::{OpenRecordRequest, ScopeFilter};
use serde_json::json;

#[derive(Debug, Parser)]
#[command(
    name = "forge-records",
    about = "Tracks work on one board: Specs, Tasks and the other Records, through the forge-records daemon.",
    after_long_help = "One daemon serves one board, the same from every folder. A Record, Check or Finding is found by its id, and a Project is named by its Project Id, such as forge. Nothing is worked out from the current directory except the default folder of checkout set. Commands that open a Record by scope take --project or --no-projects; record list and ready cover the whole board, unless filtered by one of the two."
)]
pub(crate) struct Cli {
    /// Print the result, or the failure, as one JSON object on standard output
    #[arg(long, global = true)]
    pub(crate) json: bool,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Manage Projects: Project Ids with optional Remote URLs.
    Project(projects::ProjectArgs),
    /// Run the daemon, or show which one runs
    Daemon(DaemonArgs),
    /// The Tool Contract's commands, for forgeup
    Contract(ContractArgs),
    /// Manage Records of every type the Board's Scheme declares.
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
    /// List workflow-ready work: the Open Records that may start, by their type's Ready Group.
    Ready(ReadyRecordsArgs),
    /// Record or clear where a Record's work happens: a Machine and a folder on it.
    Checkout(checkout::CheckoutArgs),
    /// Register, check, list and show the Board's Scheme Versions, which declare its Record Types.
    Scheme(scheme::SchemeArgs),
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
    /// Change which Projects an Open or In Progress Record concerns: its Project Scope.
    Project(project_scope::RecordProjectArgs),
    /// Open a Record of any type: alone in one or more Projects or --no-projects, or --under a parent.
    Open(OpenRecordArgs),
    /// Show a Record.
    Show(RecordIdArgs),
    /// List Records, optionally by Project Scope, status and Record Type.
    List(ListRecordsArgs),
    /// Edit a non-Done Record Body.
    Edit(EditRecordArgs),
    /// Start an Open Record. Refused while a direct prerequisite is unfinished or its parent is an Open Draft Type, such as a Spec on default@1.
    Start(RecordIdArgs),
    /// Complete an Open or In Progress Record. Refused while a child is unfinished.
    Done(DoneRecordArgs),
    /// Return an In Progress or Done Record to Open, clearing its resolution into the Update Log.
    Reopen(ReopenRecordArgs),
    /// Link Records through a Kind the deciding Scheme Version declares, such as child-of, waits-for, generated-by or part-of on default@1.
    Relate(RelationshipArgs),
    /// Remove a Relationship of a Kind the deciding Scheme Version declares, such as child-of on default@1.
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
    #[arg(long, value_name = "PROJECT_ID")]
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
    /// Restrict results to a Record Type, by its name on every Scheme Version.
    #[arg(long = "type")]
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
    #[command(flatten)]
    body: BodyArgs,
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
#[derive(Args, Debug)]
pub(crate) struct RelationshipArgs {
    from_id: u64,
    /// A Kind of the deciding Scheme Version (`child-of`, `waits-for`, `part-of` and
    /// `generated-by` on default@1); see `forge-records scheme show`.
    #[arg(long)]
    kind: String,
    #[arg(long = "to")]
    to_id: u64,
}
/// What `record open` takes: a type, an optional parent, and a Project Scope.
#[derive(Args, Debug)]
#[command(group(
    clap::ArgGroup::new("scope")
        .required(true)
        .multiple(true)
        .args(["project", "no_projects", "under"])
))]
pub(crate) struct OpenRecordArgs {
    /// A type of the Current Scheme Version; see `forge-records scheme show`.
    #[arg(long = "type", value_name = "TYPE")]
    record_type: String,
    /// The parent's id. The new Record is its child through the tree Kind that allows the pair,
    /// and takes the parent's whole Project Scope unless --project or --no-projects narrows it.
    #[arg(long, value_name = "ID")]
    under: Option<u64>,
    /// A tree Kind of the Current Scheme Version, needed only when more than one allows the pair;
    /// see `forge-records scheme show`.
    #[arg(long, value_name = "KIND", requires = "under")]
    kind: Option<String>,
    #[command(flatten)]
    body: BodyArgs,
    /// A Project in the Record's Project Scope. Repeat for several.
    #[arg(
        long = "project",
        value_name = "PROJECT_ID",
        conflicts_with = "no_projects"
    )]
    project: Vec<String>,
    /// Explicitly select no Projects.
    #[arg(long = "no-projects")]
    no_projects: bool,
}

impl OpenRecordArgs {
    /// The Project Scope asked for: none given takes the parent's.
    fn project_scope(&self) -> Option<Vec<String>> {
        if self.no_projects {
            Some(vec![])
        } else if self.project.is_empty() {
            None
        } else {
            Some(self.project.clone())
        }
    }
}

/// Runs a command that talks to the daemon.
pub(crate) async fn run(command: Command, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match command {
        Command::Project(args) => projects::run(args, caller).await,
        Command::Record { command } => run_record(command, caller).await,
        Command::Ready(args) => ready_records(args, caller).await,
        Command::Checkout(args) => checkout::run(args, caller).await,
        Command::Scheme(args) => scheme::run(args, caller).await,
        // Run before, outside this runtime.
        Command::Daemon(_) | Command::Contract(_) => {
            Err(Failure::unknown("this command is not run here."))
        }
    }
}

async fn run_record(command: RecordCommand, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match command {
        RecordCommand::Finding { command } => notes::run_finding(command, caller).await,
        RecordCommand::Check { command } => notes::run_check(command, caller).await,
        RecordCommand::Project(args) => project_scope::run(args, caller).await,
        RecordCommand::Open(args) => {
            let project_scope = args.project_scope();
            let body = args.body.read()?;
            let request = OpenRecordRequest {
                project_scope,
                record_type: args.record_type,
                parent_id: args.under,
                kind: args.kind,
                body,
            };
            let record = request_open_record(&caller.client()?, request).await?;
            opened(&record, caller)
        }
        RecordCommand::List(args) => {
            let status = args.status.map(|status| status.replace('-', "_"));
            let records = request_list_records(
                &caller.client()?,
                args.scope.into_filter(),
                status,
                args.record_type,
            )
            .await?;
            caller.show(&records, || render_record_list(&records))
        }
        RecordCommand::Show(args) => {
            let record = request_show_record(&caller.client()?, args.id).await?;
            shown(&record, caller)
        }
        RecordCommand::Edit(args) => {
            let body = args.body.read()?;
            let record = request_edit_record(&caller.client()?, args.id, &body).await?;
            shown(&record, caller)
        }
        RecordCommand::Start(args) => {
            let record = request_start_record(&caller.client()?, args.id).await?;
            shown(&record, caller)
        }
        RecordCommand::Done(args) => {
            let record = request_done_record(&caller.client()?, args.id, args.message).await?;
            shown(&record, caller)?;
            // One line about open Findings or failing Checks; stderr keeps JSON parseable.
            if let Some(line) = completion_notice(&record) {
                caller.notice(&line)?;
            }
            Ok(())
        }
        RecordCommand::Reopen(args) => {
            let record = request_reopen_record(&caller.client()?, args.id, args.message).await?;
            shown(&record, caller)
        }
        RecordCommand::Relate(args) => {
            let record =
                request_relate_record(&caller.client()?, args.from_id, args.to_id, args.kind)
                    .await?;
            shown(&record, caller)
        }
        RecordCommand::Unrelate(args) => {
            let record =
                request_unrelate_record(&caller.client()?, args.from_id, args.to_id, args.kind)
                    .await?;
            shown(&record, caller)
        }
        RecordCommand::Comment(args) => {
            let comment =
                request_add_record_comment(&caller.client()?, args.id, &args.message, args.author)
                    .await?;
            caller.show(&comment, || format!("Added Comment {}", comment.id))
        }
        RecordCommand::CommentDelete(args) => {
            request_delete_record_comment(&caller.client()?, args.record_id, args.comment_id)
                .await?;
            caller.show(
                &json!({"record_id": args.record_id, "comment_id": args.comment_id, "deleted": true}),
                || format!("Deleted Comment {}", args.comment_id),
            )
        }
        RecordCommand::Comments(args) => {
            let comments = request_record_comments(&caller.client()?, args.id).await?;
            caller.show(&comments, || render_record_comments(&comments))
        }
        RecordCommand::Updates(args) => {
            let updates = request_record_updates(&caller.client()?, args.id).await?;
            caller.show(&updates, || render_record_updates(&updates))
        }
    }
}

async fn ready_records(args: ReadyRecordsArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let response = request_ready_records(
        &caller.client()?,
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
                    if item.blockers.is_empty() {
                        String::new()
                    } else {
                        let blockers: Vec<String> = item
                            .blockers
                            .iter()
                            .map(|blocker| format!("{} {}", blocker.record_type, blocker.id))
                            .collect();
                        format!(" blocked by {}", blockers.join(", "))
                    },
                    item.open_draft_parent
                        .as_ref()
                        .map_or_else(String::new, |parent| format!(
                            " waiting for {} {} to start",
                            parent.record_type, parent.id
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

#[cfg(test)]
mod tests {
    use super::{Cli, Command, RecordCommand};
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
    ///
    /// Changed: a command may end by sending its output to one plain file, as `scheme show
    /// default@1 > board.toml` starts a Scheme file.
    fn plain_words(line: &str) -> Option<Vec<String>> {
        if let Some((command, file)) = line.rsplit_once(" > ") {
            let file = plain_words(file)?;
            return (file.len() == 1).then_some(()).and(plain_words(command));
        }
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
            "project list",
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
    fn the_board_and_project_ids_are_explained_in_generated_help() {
        use clap::CommandFactory;
        let mut command = Cli::command();
        let help = command.render_long_help().to_string();
        for required in ["one board", "Project Id", "current directory"] {
            assert!(help.contains(required), "missing {required}: {help}");
        }
        let help = command
            .find_subcommand_mut("project")
            .unwrap()
            .render_long_help()
            .to_string();
        for required in ["1 to 64 ASCII letters", "never change", "never checked"] {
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
            "```sh\nforge-records ready",
            "```sh\nforge-records record comment 42 --message 'unclosed\n```",
            "```sh\nforge-records task open --body - <<EOF\n# Body\nEOF\n```",
            "```sh\ncd /tmp && forge-records ready\n```",
            "```sh\nforge-records record start <id>\n```",
            "Run `forge-records\nready`.",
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
             cargo run -p forge-records -- ready\n\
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
                (12, "forge-records+ready".to_owned()),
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

    // Changed: the typed open commands are gone; `record open --type` takes a scope or a parent,
    // and `--kind` only with `--under`.
    #[test]
    fn record_open_requires_a_type_and_a_scope_or_a_parent() {
        let open = |extra: &[&str]| {
            let args = [&["forge", "record", "open", "--body", "Work"][..], extra].concat();
            Cli::try_parse_from(args).map(|cli| match cli.command {
                Command::Record {
                    command: RecordCommand::Open(args),
                } => args,
                _ => panic!("expected record open"),
            })
        };
        let args = open(&[
            "--type",
            "wayfinder",
            "--project",
            "alpha",
            "--project",
            "beta",
        ])
        .unwrap();
        assert_eq!(args.record_type, "wayfinder");
        assert_eq!(
            args.project_scope(),
            Some(vec!["alpha".into(), "beta".into()])
        );
        let args = open(&["--type", "task", "--no-projects"]).unwrap();
        assert_eq!(args.project_scope(), Some(vec![]));
        let args = open(&["--type", "task", "--under", "42", "--kind", "child-of"]).unwrap();
        assert_eq!(
            (args.under, args.kind.as_deref()),
            (Some(42), Some("child-of"))
        );
        assert_eq!(args.project_scope(), None);
        let args = open(&["--type", "task", "--under", "42", "--project", "alpha"]).unwrap();
        assert_eq!(args.project_scope(), Some(vec!["alpha".into()]));

        assert!(open(&["--type", "task"]).is_err());
        assert!(open(&["--no-projects"]).is_err());
        assert!(open(&["--type", "task", "--no-projects", "--project", "alpha"]).is_err());
        assert!(open(&["--type", "task", "--no-projects", "--kind", "child-of"]).is_err());
        assert!(open(&["--type", "task", "--no-projects", "--generated-by", "1"]).is_err());
        for removed in [
            &[
                "forge",
                "spec",
                "open",
                "--body",
                "Spec",
                "--project",
                "alpha",
            ][..],
            &["forge", "task", "open", "--body", "Task", "--no-projects"],
            &[
                "forge",
                "task",
                "under-spec",
                "--body",
                "Child",
                "--spec",
                "42",
            ],
            &[
                "forge",
                "task",
                "under-wayfinder",
                "--body",
                "Child",
                "--wayfinder",
                "43",
            ],
            &[
                "forge",
                "wayfinder",
                "open",
                "--body",
                "Map",
                "--no-projects",
            ],
            &[
                "forge",
                "grilling",
                "open",
                "--body",
                "Ask",
                "--wayfinder",
                "43",
            ],
            &[
                "forge",
                "initiative",
                "open",
                "--body",
                "Aim",
                "--no-projects",
            ],
        ] {
            assert!(Cli::try_parse_from(removed).is_err(), "{removed:?}");
        }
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
        // Changed: `--type` takes any name, and only the daemon knows which names the Board's
        // versions declare.
        assert!(Cli::try_parse_from(["forge", "record", "list", "--type", "epic"]).is_ok());
    }
}
