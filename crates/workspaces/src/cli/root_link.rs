//! `forge-workspaces root-link`: the Root Links at a Workspace Root, which lead to the files its
//! agent sessions share in its Source Repository.
use super::{Caller, Stopped};
use crate::{
    paths::printable,
    wire::root_link::{CheckRootLinks, CreateRootLinks},
};
use serde_json::json;
use std::fmt::Write as _;

#[derive(clap::Args)]
#[command(arg_required_else_help = false)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Compare the Workspace Root with the Source Repository's Root Link List, changing nothing
    Check,
    /// Make the missing Root Links, replacing and removing nothing
    Create,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Check => check(caller),
        Command::Create => create(caller),
    }
}

fn check(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let report = caller.client()?.call(&CheckRootLinks {
        scope: caller.scope()?,
    })?;
    let json = json!({"workspace": report.workspace, "findings": report.findings});
    caller.show(&json, || {
        if report.findings.is_empty() {
            return format!(
                "Workspace {}: every Root Link is in place.\n",
                report.workspace
            );
        }
        let mut shown = String::new();
        for finding in &report.findings {
            let _ = writeln!(
                shown,
                "{}: {}",
                finding.word.text(),
                printable(&finding.message)
            );
        }
        shown
    })
}

fn create(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let created = caller.client()?.call(&CreateRootLinks {
        scope: caller.scope()?,
    })?;
    let json = json!({"made": created.made, "leftovers": created.leftovers});
    caller.show(&json, || {
        let mut shown = String::new();
        if created.made.is_empty() {
            shown.push_str("nothing to make: every Root Link is in place.\n");
        }
        for path in &created.made {
            let _ = writeln!(shown, "made {}", printable(path));
        }
        for leftover in &created.leftovers {
            let _ = writeln!(
                shown,
                "{}: {}",
                leftover.word.text(),
                printable(&leftover.message)
            );
        }
        shown
    })
}
