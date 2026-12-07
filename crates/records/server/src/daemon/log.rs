//! The log, on standard error only. It holds operations and results, never what a request says
//! or environment values.
use forge_records_app::RegistrationError;
use std::ffi::OsStr;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

/// The crates whose events are logged: the daemon's and the store's, which logs migrations and
/// their backups. A library's events could hold what a request says.
const LOGGED: [&str; 2] = ["forge_records_server", "forge_records_store"];

/// Starts logging at the level `FORGE_RECORDS_LOG` holds, given here as `level`; none means
/// `info`.
///
/// # Errors
///
/// Fails for a level that is no level, and when this process already logs.
pub fn start_log(level: Option<&OsStr>) -> Result<(), RegistrationError> {
    let level = match level {
        None => LevelFilter::INFO,
        Some(value) => value
            .to_str()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| {
                RegistrationError::new(
                    "usage",
                    "FORGE_RECORDS_LOG is none of off, error, warn, info, debug and trace.",
                )
            })?,
    };
    let targets = LOGGED.iter().fold(Targets::new(), |targets, target| {
        targets.with_target(*target, level)
    });
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false),
        )
        .with(targets)
        .try_init()
        .map_err(|_| RegistrationError::new("refused", "this process already logs elsewhere."))
}
