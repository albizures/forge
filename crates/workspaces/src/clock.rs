//! Times, as milliseconds since the Unix epoch.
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
                Word::Unknown,
                "this machine's clock shows no time that can be kept.",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::milliseconds;
    use std::time::{Duration, UNIX_EPOCH};

    /// No test can set the machine's clock.
    #[test]
    fn a_time_before_1970_is_an_error_and_not_the_time_0() {
        let error = milliseconds(UNIX_EPOCH - Duration::from_millis(1)).unwrap_err();
        assert!(error.to_string().starts_with("unknown: "));
        assert_eq!(
            milliseconds(UNIX_EPOCH + Duration::from_millis(1500)),
            Ok(1500)
        );
    }
}
