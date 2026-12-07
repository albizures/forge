//! `forge-records daemon` and `forge-records contract`: the commands of the Tool Contract.
use crate::{
    Caller,
    client::answer,
    failure::Failure,
    paths::{self, DATABASE},
};
use forge_records_rpc::DaemonApiClient;
use serde_json::json;
use std::{
    ffi::OsStr,
    io::ErrorKind,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, clap::Args)]
pub(crate) struct DaemonArgs {
    #[command(subcommand)]
    command: DaemonCommand,
}

#[derive(Debug, clap::Subcommand)]
enum DaemonCommand {
    /// Run the daemon in the foreground, as a supervisor does
    Run(RunArgs),
    /// Show the CLI's and the daemon's builds, the daemon's uptime and directory
    Status,
}

#[derive(Debug, clap::Args)]
struct RunArgs {
    #[arg(
        long,
        value_name = "PATH",
        help = "Where to keep the socket, lock and database \
                [default: $FORGE_RECORDS_DIR, else ~/.local/share/forge-records]"
    )]
    dir: Option<PathBuf>,
}

#[derive(Debug, clap::Args)]
pub(crate) struct ContractArgs {
    #[command(subcommand)]
    command: ContractCommand,
}

#[derive(Debug, clap::Subcommand)]
enum ContractCommand {
    /// Print which build this is, as JSON, for forgeup
    Identity,
    /// Put back the newest backup this build can open, if the database is from a later build
    Restore(RestoreArgs),
}

#[derive(Debug, clap::Args)]
struct RestoreArgs {
    /// The daemon's directory
    #[arg(long, value_name = "PATH")]
    dir: PathBuf,
}

/// What `contract restore` found, and did.
#[derive(Debug, PartialEq, Eq)]
pub enum Restored {
    /// There is no database to replace.
    NoDatabase,
    /// The database has this schema, which this build can open, and was left as it is.
    Openable(u32),
    /// The database, of a later schema, was set aside and a backup put in its place.
    Replaced {
        /// The database's schema.
        schema: u32,
        /// The backup's path inside the directory.
        backup: String,
        /// Where the database went, inside the directory.
        set_aside: String,
    },
}

/// What only the daemon's code can do. The `forge-records` binary supplies it from the server
/// library, so that this library never depends on the daemon or the store.
pub trait Server {
    /// Runs the daemon in `directory` until the process gets SIGTERM or SIGINT. `log` is the
    /// value of `FORGE_RECORDS_LOG`, if set.
    ///
    /// # Errors
    ///
    /// Fails when the daemon cannot start, such as when another holds the directory's lock or
    /// the store is refused.
    fn run_daemon(&self, directory: PathBuf, log: Option<&OsStr>) -> Result<(), Failure>;

    /// Restores the store in `directory`, which exists, under the directory's lock.
    ///
    /// # Errors
    ///
    /// Fails while a daemon holds the lock, for a store the daemon would refuse, for a newer
    /// store without a backup this build can open, and when a file cannot be read or moved.
    /// Never with the exit that stops a supervisor.
    fn restore(&self, directory: PathBuf) -> Result<Restored, Failure>;
}

/// `daemon run` runs the server library's daemon in the foreground, outside any runtime of the
/// CLI's; `daemon status` asks the daemon.
pub(crate) fn run(args: DaemonArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match args.command {
        DaemonCommand::Run(args) => run_daemon(args, caller),
        DaemonCommand::Status => crate::runtime()?.block_on(status(caller)),
    }
}

fn run_daemon(args: RunArgs, caller: &Caller<'_>) -> Result<(), Failure> {
    let directory = match args.dir {
        Some(directory) => directory,
        None => paths::directory(caller.env).ok_or_else(|| {
            Failure::refused("refused", format!("{} Give --dir.", paths::NO_DIRECTORY))
        })?,
    };
    let directory = caller.absolute(&directory)?;
    caller.server.run_daemon(
        directory,
        caller
            .env
            .get(OsStr::new("FORGE_RECORDS_LOG"))
            .map(AsRef::as_ref),
    )
}

/// `daemon status`: the CLI's build, and what the daemon says of itself.
async fn status(caller: &mut Caller<'_>) -> Result<(), Failure> {
    let daemon = answer(caller.client()?.status()).await?;
    // A clock that shows no time shows no uptime either.
    let uptime = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|now| i64::try_from(now.as_millis()).ok())
        .map(|now| now.saturating_sub(daemon.started).max(0) / 1000);
    let json = json!({
        "cli": caller.build,
        "daemon": {
            "build": daemon.build,
            "started": daemon.started,
            "uptime_seconds": uptime,
            "directory": daemon.directory,
        },
    });
    let cli = caller.build.to_string();
    caller.show(&json, || {
        format!(
            "cli     {cli}\ndaemon  {}  up {}  {}",
            paths::printable(&daemon.build.to_string()),
            uptime.map_or_else(|| "an unknown time".to_owned(), lasted),
            paths::printable(&daemon.directory)
        )
    })
}

/// Prints the identity on one line, as JSON with or without `--json`. It reads nothing, neither
/// the environment nor a directory.
pub(crate) fn contract(args: &ContractArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    match &args.command {
        ContractCommand::Identity => {
            let json = serde_json::to_string(&caller.build.identity())
                .map_err(|error| Failure::unknown(error.to_string()))?;
            caller.line(&json)
        }
        ContractCommand::Restore(args) => restore(args, caller),
    }
}

/// Restores the directory, and prints one line. A directory that never was gets nothing, not
/// even a lock.
fn restore(args: &RestoreArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let directory = caller.absolute(&args.dir)?;
    match std::fs::symlink_metadata(&directory) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return caller.show(&json!({"restored": false, "found": "no-directory"}), || {
                "nothing to restore: the directory does not exist.".to_owned()
            });
        }
        Err(error) => {
            return Err(Failure::refused(
                "storage",
                format!("the restore could not look at its directory ({error})."),
            ));
        }
    }
    match caller.server.restore(directory)? {
        Restored::NoDatabase => {
            caller.show(&json!({"restored": false, "found": "no-database"}), || {
                "nothing to restore: there is no database.".to_owned()
            })
        }
        Restored::Openable(schema) => caller.show(
            &json!({"restored": false, "found": "openable", "schema": schema}),
            || {
                format!(
                    "nothing to restore: {DATABASE} has schema {schema}, which this forge-records can open."
                )
            },
        ),
        Restored::Replaced {
            schema,
            backup,
            set_aside,
        } => {
            let json = json!({
                "restored": true,
                "schema": schema,
                "backup": backup,
                "set_aside": set_aside,
            });
            caller.show(&json, || {
                format!(
                    "restored {} in place of {DATABASE}, which had schema {schema} and is now {}.",
                    paths::printable(&backup),
                    paths::printable(&set_aside)
                )
            })
        }
    }
}

/// Shows a duration in its largest unit.
fn lasted(seconds: i64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::lasted;

    #[test]
    fn an_uptime_is_shown_in_its_largest_unit() {
        let shown = [0, 59, 60, 3_599, 10_800, 86_400].map(lasted);
        assert_eq!(shown, ["0s", "59s", "1m", "59m", "3h", "1d"]);
    }
}
