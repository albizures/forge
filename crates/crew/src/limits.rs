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
    /// How long a launch in a herdr tab may take, from opening the tab until herdr shows the
    /// Agent; a reserved Start the CLI never settled reads as uncertain this long after it was
    /// reserved.
    pub launch: Duration,
    /// How long the CLI waits for herdr to answer a question it asks again and again, such as
    /// which protocol it speaks or what runs in a pane.
    pub lookup: Duration,
    /// How often the CLI asks herdr again while it waits for a shell's prompt or for an Agent.
    pub poll: Duration,
    /// How long `stop` gives a headless Agent's process group to end after SIGTERM, before it
    /// sends SIGKILL.
    pub grace: Duration,
    /// How long `stop` waits for the group to end after SIGKILL before it says it could not.
    pub killed: Duration,
    /// How long one `workshop` command may take before crew gives up on it.
    pub workshop: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unavailable: Duration::from_secs(5),
            database: Duration::from_secs(5),
            drain: Duration::from_secs(1),
            at_once: Duration::from_millis(500),
            follow: Duration::from_millis(200),
            launch: Duration::from_secs(30),
            lookup: Duration::from_secs(2),
            poll: Duration::from_millis(50),
            grace: Duration::from_secs(10),
            killed: Duration::from_secs(5),
            workshop: Duration::from_secs(10),
        }
    }
}
