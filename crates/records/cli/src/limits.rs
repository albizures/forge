//! Time limits, which only the library can change.
use std::time::Duration;

/// How long the CLI waits for things.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How long the CLI keeps trying to reach a daemon. Once one has a request, the CLI waits for
    /// its answer with no time limit.
    pub unavailable: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unavailable: Duration::from_secs(5),
        }
    }
}
