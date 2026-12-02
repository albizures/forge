//! `forge record check` and `forge record finding`: optional notes on any Record.
use clap::{Args, Subcommand, ValueEnum};
use forge_rpc::{FindingNote, NewCheck, Verdict};

#[derive(Debug, Subcommand)]
pub enum CheckCommand {
    /// Add a Check: a named pass or fail judgement. The newest Check of a name is current.
    Add(CheckAddArgs),
    /// Delete a Check added by mistake. The previous Check of its name becomes current.
    Delete(NoteIdArgs),
    /// List a Record's Checks, newest first.
    List(RecordArgs),
}

#[derive(Debug, Subcommand)]
pub enum FindingCommand {
    /// Raise a Finding describing one problem.
    Raise(RaiseArgs),
    /// Resolve an Open Finding, with an explanation.
    Resolve(ChangeArgs),
    /// Reopen a Resolved Finding, with an explanation.
    Reopen(ChangeArgs),
    /// List a Record's Findings and their activities, newest first.
    List(FindingListArgs),
}

#[derive(Debug, Args)]
pub struct Output {
    #[arg(long, value_name = "URL")]
    server_url: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum VerdictArg {
    Pass,
    Fail,
}

#[derive(Debug, Args)]
pub struct CheckAddArgs {
    record: u64,
    /// Compared trimmed and ignoring case with the Record's other Check names.
    #[arg(long)]
    name: String,
    #[arg(long, value_enum)]
    verdict: VerdictArg,
    #[arg(long)]
    message: String,
    #[arg(long)]
    author: Option<String>,
    #[command(flatten)]
    output: Output,
}

#[derive(Debug, Args)]
pub struct NoteIdArgs {
    id: u64,
    #[command(flatten)]
    output: Output,
}

#[derive(Debug, Args)]
pub struct RecordArgs {
    record: u64,
    #[command(flatten)]
    output: Output,
}

#[derive(Debug, Args)]
pub struct RaiseArgs {
    record: u64,
    #[arg(long)]
    message: String,
    #[arg(long)]
    author: Option<String>,
    #[command(flatten)]
    output: Output,
}

#[derive(Debug, Args)]
pub struct ChangeArgs {
    id: u64,
    #[arg(long)]
    message: String,
    #[arg(long)]
    author: Option<String>,
    #[command(flatten)]
    output: Output,
}

#[derive(Debug, Args)]
pub struct FindingListArgs {
    record: u64,
    /// Only Open Findings.
    #[arg(long)]
    open: bool,
    #[command(flatten)]
    output: Output,
}

fn print<T: serde::Serialize>(
    operation: &str,
    json: bool,
    result: Result<T, String>,
    human: impl FnOnce(&T) -> String,
) -> i32 {
    match result {
        Ok(value) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&value).expect("notes must serialize")
                );
            } else {
                println!("{}", human(&value));
            }
            0
        }
        Err(error) => {
            eprintln!("forge record {operation}: {error}");
            1
        }
    }
}

pub async fn run_check(command: CheckCommand, workspace: Option<String>) -> i32 {
    match command {
        CheckCommand::Add(args) => {
            let endpoint = super::selected_record_endpoint(
                args.output.server_url.as_deref(),
                workspace.as_deref(),
            )
            .await;
            let check = NewCheck {
                name: args.name,
                verdict: match args.verdict {
                    VerdictArg::Pass => Verdict::Pass,
                    VerdictArg::Fail => Verdict::Fail,
                },
                message: args.message,
                author: args.author,
            };
            print(
                "check add",
                args.output.json,
                forge_cli::request_check_add(endpoint, args.record, check).await,
                |check| format!("Added Check {}", check.id),
            )
        }
        CheckCommand::Delete(args) => {
            let endpoint = super::selected_record_endpoint(
                args.output.server_url.as_deref(),
                workspace.as_deref(),
            )
            .await;
            print(
                "check delete",
                args.output.json,
                forge_cli::request_check_delete(endpoint, args.id).await,
                |check| format!("Deleted Check {}", check.id),
            )
        }
        CheckCommand::List(args) => {
            let endpoint = super::selected_record_endpoint(
                args.output.server_url.as_deref(),
                workspace.as_deref(),
            )
            .await;
            print(
                "check list",
                args.output.json,
                forge_cli::request_check_list(endpoint, args.record).await,
                |checks| forge_cli::render_checks(checks),
            )
        }
    }
}

pub async fn run_finding(command: FindingCommand, workspace: Option<String>) -> i32 {
    match command {
        FindingCommand::Raise(args) => {
            let endpoint = super::selected_record_endpoint(
                args.output.server_url.as_deref(),
                workspace.as_deref(),
            )
            .await;
            let note = FindingNote {
                message: args.message,
                author: args.author,
            };
            print(
                "finding raise",
                args.output.json,
                forge_cli::request_finding_raise(endpoint, args.record, note).await,
                |finding| format!("Raised Finding {}", finding.id),
            )
        }
        FindingCommand::Resolve(args) => change(args, true, workspace).await,
        FindingCommand::Reopen(args) => change(args, false, workspace).await,
        FindingCommand::List(args) => {
            let endpoint = super::selected_record_endpoint(
                args.output.server_url.as_deref(),
                workspace.as_deref(),
            )
            .await;
            print(
                "finding list",
                args.output.json,
                forge_cli::request_finding_list(endpoint, args.record, args.open).await,
                |findings| forge_cli::render_findings(findings),
            )
        }
    }
}

async fn change(args: ChangeArgs, resolve: bool, workspace: Option<String>) -> i32 {
    let endpoint =
        super::selected_record_endpoint(args.output.server_url.as_deref(), workspace.as_deref())
            .await;
    let note = FindingNote {
        message: args.message,
        author: args.author,
    };
    let (operation, done) = if resolve {
        ("finding resolve", "Resolved")
    } else {
        ("finding reopen", "Reopened")
    };
    print(
        operation,
        args.output.json,
        forge_cli::request_finding_change(endpoint, args.id, resolve, note).await,
        |finding| format!("{done} Finding {}", finding.id),
    )
}
