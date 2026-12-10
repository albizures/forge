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
    /// How long after a headless launch an Agent that ends with nothing logged counts as never
    /// started: `start` waits this long before it says started.
    pub at_once: Duration,
    /// How often `logs --follow` looks for more.
    pub follow: Duration,
    /// How long `stop` gives a headless Agent's process group to end after SIGTERM, before it
    /// sends SIGKILL.
    pub grace: Duration,
    /// How long `stop` waits for the group to end after SIGKILL before it says it could not.
    pub killed: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unavailable: Duration::from_secs(5),
            database: Duration::from_secs(5),
            drain: Duration::from_secs(1),
            at_once: Duration::from_millis(500),
            follow: Duration::from_millis(200),
            grace: Duration::from_secs(10),
            killed: Duration::from_secs(5),
        }
    }
}
