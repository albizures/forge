//! The log, on standard error only. It holds ids, operations and results, and never Summaries,
//! Bodies, authors, paths given by callers or environment values.
use crate::{
    failure::{Failure, Word},
    paths::Env,
};
use std::ffi::OsStr;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

/// Starts logging at the level in `FORGE_MEMORY_LOG`. Only this crate's own events are logged,
/// because a library's could hold what a request says.
pub(crate) fn start(env: &Env) -> Result<(), Failure> {
    let level = match env.get(OsStr::new("FORGE_MEMORY_LOG")) {
        None => LevelFilter::INFO,
        Some(value) => value
            .to_str()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| {
                Failure::new(
                    Word::Usage,
                    "FORGE_MEMORY_LOG is none of off, error, warn, info, debug and trace.",
                )
            })?,
    };
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false),
        )
        .with(Targets::new().with_target(env!("CARGO_CRATE_NAME"), level))
        .try_init()
        .map_err(|_| Failure::refused("this process already logs elsewhere."))
}
