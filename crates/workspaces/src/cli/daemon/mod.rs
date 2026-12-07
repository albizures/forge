mod status;

use super::{Caller, Stopped};
use crate::{
    daemon::{self, DaemonConfig},
    failure::Failure,
    paths,
};
use std::path::PathBuf;

#[derive(clap::Args)]
#[command(arg_required_else_help = false)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Run the daemon in the foreground, as a supervisor does
    Run(RunArgs),
    /// Show the CLI's and the daemon's builds, the daemon's uptime and directory
    Status,
}

#[derive(clap::Args)]
struct RunArgs {
    #[arg(
        long,
        value_name = "PATH",
        help = "Where to keep the socket, lock and database \
                [default: $FORGE_WORKSPACES_DIR, else ~/.local/share/forge-workspaces]"
    )]
    dir: Option<PathBuf>,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Run(args) => run_daemon(args, caller),
        Command::Status => status::run(caller),
    }
}

fn run_daemon(args: RunArgs, caller: &Caller<'_>) -> Result<(), Stopped> {
    let directory = match args.dir {
        Some(directory) => directory,
        None => paths::directory(caller.env)
            .ok_or_else(|| Failure::refused(format!("{} Give --dir.", paths::NO_DIRECTORY)))?,
    };
    let directory = caller.absolute(&directory)?;
    daemon::log::start(caller.env)?;
    daemon::run_until_signalled(DaemonConfig {
        directory,
        limits: caller.limits,
        build: caller.build.clone(),
        git: None,
    })?;
    Ok(())
}
