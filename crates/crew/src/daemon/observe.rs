//! Observing a Start's Place, only when a command looks at it: crew never watches on a timer, and
//! what it observes never makes it act.
use super::{Shared, starts::start_id};
use crate::{
    clock,
    failure::Failure,
    herdr::Herdr,
    kind::Terminal,
    process,
    wire::starts::{Settled, Start, State},
};
use std::{path::Path, time::Instant};

/// The Start as it stands once observed: a Running one whose Agent has gone is Ended, and an
/// uncertain one whose Agent was seen running is started. One that cannot be observed is left as
/// it is.
pub(super) fn observe(shared: &Shared, start: Start) -> Result<Start, Failure> {
    if !start.state.is_running() {
        return Ok(start);
    }
    match seen(shared, &start) {
        Seen::Gone => shared.store.ended(start_id(&start.id)?, clock::now()?),
        Seen::Running if start.state == State::Uncertain => {
            shared
                .store
                .settle(start_id(&start.id)?, Settled::Started, None, clock::now()?)
        }
        Seen::Running | Seen::Unknown => Ok(start),
    }
}

/// Each of them, as [`observe`] does.
pub(super) fn observe_all(shared: &Shared, starts: Vec<Start>) -> Result<Vec<Start>, Failure> {
    starts
        .into_iter()
        .map(|start| observe(shared, start))
        .collect()
}

/// What was seen of a Start's Agent.
enum Seen {
    Running,
    Gone,
    /// Its Place could not be observed, or crew cannot observe it.
    Unknown,
}

/// Looks at the Start's Place.
fn seen(shared: &Shared, start: &Start) -> Seen {
    let place = &start.place;
    match (start.terminal, &start.workshop) {
        // Headless on the host: the recorded group's leader, told from a later process with its
        // number by its start time.
        (Terminal::Headless, None) => match (place.process_group, &place.process_started) {
            (Some(group), Some(started)) if process::runs(group, started) => Seen::Running,
            (Some(_), Some(_)) => Seen::Gone,
            _ => Seen::Unknown,
        },
        // A herdr tab: whether the recorded herdr shows an agent of the Kind in the recorded
        // pane. A pane or tab that is gone shows none.
        (Terminal::Herdr, None) => {
            let (Some(socket), Some(pane)) = (&place.herdr_socket, &place.herdr_pane) else {
                return Seen::Unknown;
            };
            let herdr = Herdr {
                socket: Path::new(socket),
            };
            match herdr.shows(start.kind.name(), pane, Instant::now() + shared.lookup) {
                Ok(true) => Seen::Running,
                Ok(false) => Seen::Gone,
                Err(error) => {
                    tracing::info!(start = start.id, %error, "herdr did not say");
                    Seen::Unknown
                }
            }
        }
        _ => Seen::Unknown,
    }
}
