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
    workshop::Workshop,
};
use std::{path::Path, time::Instant};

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
    match runs(shared, &start) {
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
fn runs(shared: &Shared, start: &Start) -> Option<bool> {
    match (start.terminal, &start.workshop) {
        // Headless on the host: the recorded group's leader, told from a later process with its
        // number by its start time.
        (Terminal::Headless, None) => {
            match (start.place.process_group, &start.place.process_started) {
                (Some(group), Some(started)) => Some(process::runs(group, started)),
                _ => None,
            }
        }
        // A herdr tab: whether the recorded herdr shows an agent of the Kind in the recorded
        // pane. A pane or tab that is gone shows none; a herdr that does not say tells nothing.
        (Terminal::Herdr, None) => {
            let (Some(socket), Some(pane)) = (&start.place.herdr_socket, &start.place.herdr_pane)
            else {
                return None;
            };
            let herdr = Herdr {
                socket: Path::new(socket),
            };
            herdr
                .shows(start.kind.name(), pane, Instant::now() + shared.lookup)
                .inspect_err(|error| tracing::info!(start = start.id, %error, "herdr did not say"))
                .ok()
        }
        // Headless in a workshop: the same check inside, through `workshop exec`, with the
        // `workshop` program the CLI found. A workshop that does not say tells nothing.
        (Terminal::Headless, Some(name)) => {
            let workshop = in_workshop(start, name, shared.workshop)?;
            let (Some(group), Some(started)) =
                (start.place.workshop_group, &start.place.workshop_started)
            else {
                return None;
            };
            workshop
                .runs(group, started)
                .inspect_err(
                    |error| tracing::info!(start = start.id, %error, "the workshop did not say"),
                )
                .ok()
        }
        (Terminal::Herdr, Some(_)) => None,
    }
}

/// The recorded workshop of a Start, as the daemon reaches it.
fn in_workshop(start: &Start, name: &str, wait: std::time::Duration) -> Option<Workshop> {
    let (Some(program), Some(project)) =
        (&start.place.workshop_program, &start.place.project_folder)
    else {
        return None;
    };
    Some(Workshop {
        program: program.into(),
        name: name.to_owned(),
        project: project.into(),
        env: None,
        wait,
    })
}
