//! Time limits, which only the library can change.
use std::time::Duration;

/// How long the CLI and the daemon wait for things.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How long the CLI keeps trying to reach a daemon. With zero it tries once.
    pub unavailable: Duration,
    /// How long the CLI waits for the answer to a request it has sent. It outlasts `database`, so
    /// that a locked database is reported as such.
    pub answer: Duration,
    /// How long `wait` goes on with no word from a daemon.
    pub silence: Duration,
    /// How long `notices --wait` pauses before it asks for a daemon again. It does so without end,
    /// so more rarely than a command that gives up.
    pub again: Duration,
    /// How long after the end of its `--timeout` a `notices --wait` still lets the daemon say that
    /// nothing came. One that hung up first would count as gone.
    pub grace: Duration,
    /// How often the daemon tells a pending wait, or `notices --wait`, that it is still there.
    pub sign: Duration,
    /// How long the daemon waits for a database that something else has locked.
    pub database: Duration,
    /// How long a stopping daemon lets commands it has received finish.
    pub drain: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unavailable: Duration::from_secs(5),
            answer: Duration::from_secs(15),
            silence: Duration::from_secs(30),
            again: Duration::from_secs(3),
            grace: Duration::from_secs(1),
            sign: Duration::from_secs(10),
            database: Duration::from_secs(5),
            drain: Duration::from_secs(1),
        }
    }
}
