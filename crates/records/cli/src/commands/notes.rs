//! `forge-records record check` and `forge-records record finding`: optional notes on any Record.
use crate::{
    Caller,
    failure::Failure,
    requests::{
        render_checks, render_findings, request_check_add, request_check_delete,
        request_check_list, request_finding_change, request_finding_list, request_finding_raise,
    },
};
use clap::{Args, Subcommand, ValueEnum};
use forge_records_rpc::{FindingNote, FindingState, NewCheck, Verdict};

#[derive(Debug, Subcommand)]
pub(crate) enum CheckCommand {
    /// Add a Check: a named pass or fail judgement. The newest Check of a name is current.
    Add(CheckAddArgs),
    /// Delete a Check added by mistake. The previous Check of its name becomes current.
    Delete(NoteIdArgs),
    /// List a Record's Checks, newest first.
    List(RecordArgs),
}

#[derive(Debug, Subcommand)]
pub(crate) enum FindingCommand {
    /// Raise a Finding describing one problem.
    Raise(RaiseArgs),
    /// Resolve an Open Finding, with an explanation.
    Resolve(ChangeArgs),
    /// Reopen a Resolved Finding, with an explanation.
    Reopen(ChangeArgs),
    /// List a Record's Findings and their activities, newest first.
    List(FindingListArgs),
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum VerdictArg {
    Pass,
    Fail,
}

#[derive(Debug, Args)]
pub(crate) struct CheckAddArgs {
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
}

#[derive(Debug, Args)]
pub(crate) struct NoteIdArgs {
    id: u64,
}

#[derive(Debug, Args)]
pub(crate) struct RecordArgs {
    record: u64,
}

#[derive(Debug, Args)]
pub(crate) struct RaiseArgs {
    record: u64,
    #[arg(long)]
    message: String,
    #[arg(long)]
    author: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct ChangeArgs {
    id: u64,
    #[arg(long)]
    message: String,
    #[arg(long)]
    author: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct FindingListArgs {
    record: u64,
    /// Only Open Findings.
    #[arg(long)]
    open: bool,
}

pub(super) async fn run_check(
    command: CheckCommand,
    caller: &mut Caller<'_>,
) -> Result<(), Failure> {
    let endpoint = caller.endpoint()?;
    match command {
        CheckCommand::Add(args) => {
            let check = NewCheck {
                name: args.name,
                verdict: match args.verdict {
                    VerdictArg::Pass => Verdict::Pass,
                    VerdictArg::Fail => Verdict::Fail,
                },
                message: args.message,
                author: args.author,
            };
            let check = request_check_add(&endpoint, args.record, check).await?;
            caller.show(&check, || format!("Added Check {}", check.id))
        }
        CheckCommand::Delete(args) => {
            let check = request_check_delete(&endpoint, args.id).await?;
            caller.show(&check, || format!("Deleted Check {}", check.id))
        }
        CheckCommand::List(args) => {
            let checks = request_check_list(&endpoint, args.record).await?;
            caller.show(&checks, || render_checks(&checks))
        }
    }
}

pub(super) async fn run_finding(
    command: FindingCommand,
    caller: &mut Caller<'_>,
) -> Result<(), Failure> {
    let endpoint = caller.endpoint()?;
    let (args, to, done) = match command {
        FindingCommand::Raise(args) => {
            let note = FindingNote {
                message: args.message,
                author: args.author,
            };
            let finding = request_finding_raise(&endpoint, args.record, note).await?;
            return caller.show(&finding, || format!("Raised Finding {}", finding.id));
        }
        FindingCommand::List(args) => {
            let findings = request_finding_list(&endpoint, args.record, args.open).await?;
            return caller.show(&findings, || render_findings(&findings));
        }
        FindingCommand::Resolve(args) => (args, FindingState::Resolved, "Resolved"),
        FindingCommand::Reopen(args) => (args, FindingState::Open, "Reopened"),
    };
    let note = FindingNote {
        message: args.message,
        author: args.author,
    };
    let finding = request_finding_change(&endpoint, args.id, to, note).await?;
    caller.show(&finding, || format!("{done} Finding {}", finding.id))
}
