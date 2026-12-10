//! Observing a Start's Place, only when a command looks at it: crew never watches on a timer, and
//! what it observes never makes it act.
use super::{Shared, starts::start_id};
use crate::{
    clock,
    failure::Failure,
    kind::Terminal,
    process,
    wire::starts::{Settled, Start, State},
};

/// The Start as it stands once observed. A reserved one the CLI never settled within the launch
/// deadline is uncertain. A Running one whose Agent has gone is Ended, and an uncertain one seen
/// running is started. One that cannot be observed is left as it is.
pub(super) fn observe(shared: &Shared, start: Start) -> Result<Start, Failure> {
    let now = clock::now()?;
    let deadline = i64::try_from(shared.launch.as_millis()).unwrap_or(i64::MAX);
    let start = if start.state == State::Reserved && now - start.reserved_at >= deadline {
        shared.store.lapse(start_id(&start.id)?, now)?
    } else {
        start
    };
    if !start.state.is_running() {
        return Ok(start);
    }
    match runs(&start) {
        Some(false) => shared.store.ended(start_id(&start.id)?, now),
        Some(true) if start.state == State::Uncertain => {
            shared
                .store
                .settle(start_id(&start.id)?, Settled::Started, None, now)
        }
        _ => Ok(start),
    }
}

/// Each of them, as [`observe`] does.
pub(super) fn observe_all(shared: &Shared, starts: Vec<Start>) -> Result<Vec<Start>, Failure> {
    starts
        .into_iter()
        .map(|start| observe(shared, start))
        .collect()
}

/// Whether the Start's Agent was seen running, or seen gone; none for a Place crew cannot
/// observe.
fn runs(start: &Start) -> Option<bool> {
    match (start.terminal, &start.workshop) {
        // Headless on the host: the recorded group's leader, told from a later process with its
        // number by its start time.
        (Terminal::Headless, None) => {
            match (start.place.process_group, &start.place.process_started) {
                (Some(group), Some(started)) => Some(process::runs(group, started)),
                _ => None,
            }
        }
        _ => None,
    }
}
