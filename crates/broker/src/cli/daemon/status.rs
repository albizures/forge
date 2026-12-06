//! `forge-broker daemon status`.
use super::{Caller, Stopped};
use crate::{
    client::Client,
    clock,
    failure::{Failure, Word},
    identity,
    paths::printable,
    wire::status::{DaemonStatus, Status},
};
use std::io;

/// Where the daemon's log is: forgeup's, or that of whatever else supervises it.
const LOG: &str = "forgeup logs broker, or the log of the supervisor that runs it";

pub(super) fn run(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let client = caller.client()?;
    let daemon = client
        .call(&Status {})
        .map_err(|failure| explained(failure, &client, caller))?;
    writeln!(caller.stdout, "cli     {}", caller.build)?;
    print(&daemon, caller)?;
    Ok(())
}

/// Prints the line for a daemon.
pub(super) fn print(daemon: &DaemonStatus, caller: &mut Caller<'_>) -> io::Result<()> {
    writeln!(
        caller.stdout,
        "daemon  {}  up {}  {}",
        printable(&daemon.build.to_string()),
        clock::now().map_or_else(
            |_| "an unknown time".to_owned(),
            |now| lasted(now.saturating_sub(daemon.started))
        ),
        printable(&daemon.directory)
    )
}

/// Adds why nothing answers, and where the Operator finds more.
fn explained(mut failure: Failure, client: &Client, caller: &Caller<'_>) -> Failure {
    if failure.word != Word::BrokerUnavailable {
        return failure;
    }
    if let Some(why) = client.why_unreachable() {
        failure.message = format!("{} {why}", failure.message);
    }
    if identity::is_agent(caller.env) {
        failure
    } else {
        failure.next(LOG)
    }
}

/// Shows a duration in its largest unit.
fn lasted(milliseconds: i64) -> String {
    let seconds = milliseconds.max(0) / 1000;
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
        let shown = [0, 59_999, 60_000, 3_599_999, 10_800_000, 86_400_000, -5].map(lasted);
        assert_eq!(shown, ["0s", "59s", "1m", "59m", "3h", "1d", "0s"]);
    }
}
