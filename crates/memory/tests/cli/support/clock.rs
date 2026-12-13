//! A clock that a test sets.
use forge_memory::Clock;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

/// The time a [`TestClock`] first shows, in milliseconds since the Unix epoch:
/// 2026-12-13T12:01:58.098Z.
pub const NOW: u64 = 1_797_163_318_098;

/// Stands still until it is advanced.
#[derive(Clone)]
pub struct TestClock(Arc<AtomicU64>);

impl TestClock {
    pub fn new() -> Self {
        Self(Arc::new(AtomicU64::new(NOW)))
    }

    /// The same clock, for a daemon to read.
    pub fn clock(&self) -> Clock {
        let time = Arc::clone(&self.0);
        Clock::new(move || UNIX_EPOCH + Duration::from_millis(time.load(Ordering::SeqCst)))
    }

    pub fn advance(&self, time: Duration) {
        let milliseconds = u64::try_from(time.as_millis()).unwrap();
        self.0.fetch_add(milliseconds, Ordering::SeqCst);
    }
}
