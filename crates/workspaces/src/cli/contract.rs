//! `forge-workspaces contract`: the Tool Contract's commands, which need no daemon.
use super::{Caller, Stopped};

#[derive(clap::Args)]
#[command(arg_required_else_help = false)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Print which build this is, as JSON, for forgeup
    Identity,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Identity => identity(caller),
    }
}

/// Prints the identity on one line, as JSON with or without `--json`. It reads nothing, neither
/// the environment nor a directory.
fn identity(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let json = serde_json::to_string(&caller.build.identity())
        .map_err(|error| Stopped::Output(error.into()))?;
    writeln!(caller.stdout, "{json}")?;
    Ok(())
}
