//! `forge-memory daemon status`.
use super::{Caller, Stopped};
use crate::{clock::Clock, paths::printable, wire::status::Status};
use serde_json::json;

pub(super) fn run(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let daemon = caller.client()?.call(&Status {})?;
    // A clock that shows no time shows no uptime either.
    let uptime = Clock::default()
        .now()
        .ok()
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
            "cli     {cli}\ndaemon  {}  up {}  {}\n",
            printable(&daemon.build.to_string()),
            uptime.map_or_else(|| "an unknown time".to_owned(), lasted),
            printable(&daemon.directory)
        )
    })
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
