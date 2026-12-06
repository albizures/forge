//! `forge-broker contract`: the Tool Contract's commands, which need no daemon.
use super::{Caller, Stopped};
use crate::{
    daemon::Lock,
    failure::{Failure, Word},
    paths::DATABASE,
    store::{self, Restored},
};
use std::{io::ErrorKind, path::PathBuf};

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
    /// Put back the newest backup this build can open, if the database is from a later build
    Restore(RestoreArgs),
}

#[derive(clap::Args)]
struct RestoreArgs {
    /// The daemon's directory
    #[arg(long, value_name = "PATH")]
    dir: PathBuf,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Identity => identity(caller),
        Command::Restore(args) => restore(args, caller),
    }
}

/// Prints the identity on one line. It reads nothing, neither the environment nor a directory.
fn identity(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let json = serde_json::to_string(&caller.build.identity())
        .map_err(|error| Stopped::Output(error.into()))?;
    writeln!(caller.stdout, "{json}")?;
    Ok(())
}

/// Restores the directory under its lock, so never beneath a running daemon, and prints one line.
fn restore(args: RestoreArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let directory = caller.absolute(args.dir)?;
    // A directory that never was gets nothing, not even a lock.
    let missing = match std::fs::symlink_metadata(&directory) {
        Ok(_) => false,
        Err(error) if error.kind() == ErrorKind::NotFound => true,
        Err(error) => {
            return Err(Failure::new(
                Word::StorageError,
                format!("the restore could not look at its directory ({error})."),
            )
            .into());
        }
    };
    if missing {
        writeln!(
            caller.stdout,
            "nothing to restore: the directory does not exist."
        )?;
        return Ok(());
    }
    let _lock = Lock::take(&directory)?;
    match store::restore(&directory)? {
        Restored::NoDatabase => {
            writeln!(caller.stdout, "nothing to restore: there is no database.")?;
        }
        Restored::Openable(schema) => writeln!(
            caller.stdout,
            "nothing to restore: {DATABASE} has schema {schema}, which this broker can open."
        )?,
        Restored::Replaced {
            schema,
            backup,
            set_aside,
        } => writeln!(
            caller.stdout,
            "restored {backup} in place of {DATABASE}, which had schema {schema} and is now {set_aside}."
        )?,
    }
    Ok(())
}
