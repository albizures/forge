//! `forge-records daemon` and `forge-records contract`: the commands of the Tool Contract.
use crate::{Caller, client::answer, failure::Failure, paths};
use forge_records_rpc::DaemonApiClient;
use serde_json::json;
use std::{
    ffi::OsStr,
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
    match args.command {
        ContractCommand::Identity => {
            let json = serde_json::to_string(&caller.build.identity())
                .map_err(|error| Failure::unknown(error.to_string()))?;
            caller.line(&json)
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
