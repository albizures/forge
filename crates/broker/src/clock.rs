//! Times: stored as milliseconds since the Unix epoch and shown in the local time zone.
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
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
