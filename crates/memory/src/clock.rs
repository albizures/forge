//! Times, as milliseconds since the Unix epoch, and the clock they are read from.
use crate::failure::{Failure, Word};
use std::{
    fmt,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

/// Where the daemon reads the time. The default is the machine's clock, which the binary always
/// uses; only the library can replace it.
#[derive(Clone)]
pub struct Clock(Arc<dyn Fn() -> SystemTime + Send + Sync>);

impl Clock {
    /// A clock that shows what `time` returns each time it is read.
    pub fn new(time: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        Self(Arc::new(time))
    }

    /// The time now.
    pub(crate) fn now(&self) -> Result<i64, Failure> {
        (self.0)()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|since| i64::try_from(since.as_millis()).ok())
            .ok_or_else(|| {
                Failure::new(
                    Word::Unknown,
                    "this machine's clock shows no time that can be kept.",
                )
            })
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new(SystemTime::now)
    }
}

impl fmt::Debug for Clock {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Clock")
    }
}
