mod install;
mod restart;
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
    /// Run the daemon in the foreground, for development
    Run(RunArgs),
    /// Install or repair the systemd user service, for the Operator
    Install,
    /// Restart the service and wait for a daemon of this build, for the Operator
    Restart,
    /// Show what is running, or why nothing can be reached
    Status,
}

#[derive(clap::Args)]
struct RunArgs {
    #[arg(
        long,
        value_name = "PATH",
        help = "Where to keep the socket, lock and database \
                [default: $FORGE_BROKER_DIR, else ~/.local/share/forge-broker]"
    )]
    dir: Option<PathBuf>,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Run(args) => run_daemon(args, caller),
        Command::Install => install::run(caller),
        Command::Restart => restart::run(caller),
        Command::Status => status::run(caller),
    }
}

fn run_daemon(args: RunArgs, caller: &Caller<'_>) -> Result<(), Stopped> {
    let directory = match args.dir {
        Some(directory) => directory,
        None => paths::directory(caller.env)
            .ok_or_else(|| Failure::refused(format!("{} Give --dir.", paths::NO_DIRECTORY)))?,
    };
    let directory = caller
        .directory
        .as_ref()
        .map(|current| current.join(&directory))
        .or_else(|| directory.is_absolute().then_some(directory))
        .ok_or_else(|| Failure::refused("the current directory cannot be read."))?;
    daemon::log::start(caller.env)?;
    daemon::run_until_signalled(DaemonConfig {
        directory,
        limits: caller.limits,
        build: caller.build.clone(),
    })?;
    Ok(())
}
