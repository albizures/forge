//! Observing a Start's Place, only when a command looks at it: crew never watches on a timer, and
//! what it observes never makes it act.
use super::{Shared, starts::start_id};
use crate::{clock, failure::Failure, kind::Terminal, process, wire::starts::Start};

/// The Start as it stands once observed: a Running one whose Agent has gone is Ended. One that
/// cannot be observed is left as it is.
pub(super) fn observe(shared: &Shared, start: Start) -> Result<Start, Failure> {
    if start.state.is_running() && gone(&start) {
        shared.store.ended(start_id(&start.id)?, clock::now()?)
    } else {
        Ok(start)
    }
}

/// Each of them, as [`observe`] does.
pub(super) fn observe_all(shared: &Shared, starts: Vec<Start>) -> Result<Vec<Start>, Failure> {
    starts
        .into_iter()
        .map(|start| observe(shared, start))
        .collect()
}

/// Whether the Start's Agent was seen to have gone. A Place crew cannot observe has not.
fn gone(start: &Start) -> bool {
    match (start.terminal, &start.workshop) {
        // Headless on the host: the recorded group's leader, told from a later process with its
        // number by its start time.
        (Terminal::Headless, None) => {
            match (start.place.process_group, &start.place.process_started) {
                (Some(group), Some(started)) => !process::runs(group, started),
                _ => false,
            }
        }
        _ => false,
    }
}
