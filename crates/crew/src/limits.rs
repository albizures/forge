//! Time limits, which only the library can change.
use std::time::Duration;

/// How long the CLI and the daemon wait for things.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How long the CLI keeps trying to reach a daemon. Once one has a request, the CLI waits for
    /// its answer with no time limit.
    pub unavailable: Duration,
    /// How long the daemon waits for a database that something else has locked.
    pub database: Duration,
    /// How long a stopping daemon lets commands it has received finish.
    pub drain: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unavailable: Duration::from_secs(5),
            database: Duration::from_secs(5),
            drain: Duration::from_secs(1),
        }
    }
}
