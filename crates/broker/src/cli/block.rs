//! The Principals whose Identity Tokens broker refuses. The Operator's only.
use super::{Caller, Stopped};
use crate::{
    blocks, clock,
    failure::Failure,
    identity::check_operator,
    wire::block::{BlockAdd, BlockList, BlockRemove, Blocked},
};
use clap::Subcommand;
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,

    /// Manage blocks as the Operator (people only); every block command needs it
    #[arg(long, global = true)]
    operator: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Refuse every token naming this Principal, from the next request on; its Participant stays
    Add {
        /// The Principal, as `participants <name>` shows it
        principal: String,
    },
    /// Show each Blocked Principal and when it was Blocked
    List,
    /// Accept this Principal's tokens again, from the next request on
    Remove {
        /// The Principal, as `block list` shows it
        principal: String,
    },
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    if !args.operator {
        return Err(Failure::refused("block is the Operator's, and needs --operator.").into());
    }
    check_operator(caller.env)?;
    match args.command {
        Command::Add { principal } => {
            // Checked here too, so that nothing is sent that the daemon would refuse.
            blocks::principal(&principal)?;
            let added = caller.client()?.call(&BlockAdd { principal })?;
            writeln!(caller.stdout, "blocked Principal {}", added.principal)?;
        }
        Command::List => {
            let listed = caller.client()?.call(&BlockList {})?;
            print_list(&listed, caller.stdout)?;
        }
        Command::Remove { principal } => {
            blocks::principal(&principal)?;
            let removed = caller.client()?.call(&BlockRemove { principal })?;
            writeln!(
                caller.stdout,
                "no longer blocks Principal {}",
                removed.principal
            )?;
        }
    }
    Ok(())
}

fn print_list(listed: &[Blocked], out: &mut dyn Write) -> io::Result<()> {
    if listed.is_empty() {
        return writeln!(out, "no Principals are Blocked");
    }
    // Every Principal is a UUID, 36 characters long.
    let width = 36;
    writeln!(out, "{:<width$}  BLOCKED", "PRINCIPAL")?;
    for blocked in listed {
        writeln!(
            out,
            "{:<width$}  {}",
            blocked.principal,
            clock::local(blocked.blocked_at)
        )?;
    }
    Ok(())
}
