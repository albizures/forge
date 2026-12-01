//! Time limits, which only the library can change.
use std::time::Duration;

/// How long the CLI and the daemon wait for things.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How long the CLI keeps trying to reach a daemon.
    pub unavailable: Duration,
    /// How long the CLI waits for the answer to a request it has sent. It outlasts `database`
    /// before and after a `lookup`, so that a locked database is reported as such.
    pub answer: Duration,
    /// How long `wait` goes on with no word from a daemon.
    pub silence: Duration,
    /// How often the daemon tells a pending wait that it is still there.
    pub sign: Duration,
    /// How long the daemon waits for an answer from herdr.
    pub lookup: Duration,
    /// How long a Session must be absent from its herdr to have Ended.
    pub absence: Duration,
    /// How often a pending wait on Requests has herdr asked.
    pub check: Duration,
    /// How long a Spawn may take, from the tab on.
    pub spawn: Duration,
    /// How long a new pane's shell must be seen at its prompt.
    pub prompt: Duration,
    /// How often a Spawn looks for the Child in herdr.
    pub look: Duration,
    /// How long the daemon waits for a database that something else has locked.
    pub database: Duration,
    /// How long a stopping daemon lets commands it has received finish.
    pub drain: Duration,
    /// How long the CLI waits for the service manager, and for a restarted daemon.
    pub service: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            unavailable: Duration::from_secs(5),
            answer: Duration::from_secs(15),
            silence: Duration::from_secs(30),
            sign: Duration::from_secs(10),
            lookup: Duration::from_secs(2),
            absence: Duration::from_secs(10),
            check: Duration::from_secs(10),
            spawn: Duration::from_secs(30),
            prompt: Duration::from_millis(50),
            look: Duration::from_millis(250),
            database: Duration::from_secs(5),
            drain: Duration::from_secs(1),
            service: Duration::from_secs(30),
        }
    }
}
