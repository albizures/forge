//! Times: stored as milliseconds since the Unix epoch and shown in the local time zone.
use crate::failure::{Failure, Word};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now() -> Result<i64, Failure> {
    milliseconds(SystemTime::now())
}

fn milliseconds(time: SystemTime) -> Result<i64, Failure> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .ok_or_else(|| {
            Failure::new(
                Word::BrokerUnavailable,
                "this machine's clock shows no time that can be stored.",
            )
            .next("tell your user to set the clock.")
        })
}

/// The nanoseconds since this machine started. Unlike [`now`] it never goes back, so it orders what
/// different processes of one machine did.
pub(crate) fn since_boot() -> u64 {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    // Neither part is negative, and they fit for centuries.
    let part = |part: i64| u64::try_from(part).unwrap_or_default();
    part(time.tv_sec)
        .saturating_mul(1_000_000_000)
        .saturating_add(part(time.tv_nsec))
}

/// Shows a time as `14:02`, with its date if that is not today.
///
/// `SQLite` converts it, because the standard library knows no time zones.
pub(crate) fn local(time: i64) -> String {
    let shown = rusqlite::Connection::open_in_memory().and_then(|sqlite| {
        sqlite.query_row(
            "SELECT strftime(CASE WHEN date(?1, 'unixepoch', 'localtime') = date('now', 'localtime')
                                  THEN '%H:%M' ELSE '%Y-%m-%d %H:%M' END,
                             ?1, 'unixepoch', 'localtime')",
            [time / 1000],
            |row| row.get(0),
        )
    });
    shown.unwrap_or_else(|_| "an unknown time".to_owned())
}

#[cfg(test)]
mod tests {
    use super::milliseconds;
    use std::time::{Duration, UNIX_EPOCH};

    /// No test can set the machine's clock.
    #[test]
    fn a_time_before_1970_is_an_error_and_not_the_time_0() {
        let error = milliseconds(UNIX_EPOCH - Duration::from_millis(1)).unwrap_err();
        assert!(error.to_string().starts_with("broker unavailable: "));
        assert_eq!(
            milliseconds(UNIX_EPOCH + Duration::from_millis(1500)),
            Ok(1500)
        );
    }
}
