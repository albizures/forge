//! `forge-crew stop`: the daemon gives the Running Start's Place handle, the CLI ends its Agent's
//! process and has the daemon record the Start stopped. It never ends the Agent's Principal.
use super::{Caller, Stopped};
use crate::{
    failure::{Failure, Word},
    headless::{self, HostGroup},
    herdr::Herdr,
    kind::Terminal,
    wire::starts::{self, Shown, Start, State, StopHandle},
    workshop::{Workshop, WorkshopGroup},
};
use std::{path::Path, time::Instant};

#[derive(clap::Args)]
pub(super) struct Args {
    /// A Start id, such as s12, or a Label for its Running Agent
    #[arg(value_name = "START|LABEL")]
    selector: String,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let client = caller.client()?;
    let start = client
        .call(&StopHandle {
            selector: args.selector,
        })?
        .start;
    // Ended before it was asked to stop: there is nothing to do.
    let start = if start.state == State::Ended {
        start
    } else {
        end(&start, caller)?;
        client.call(&starts::Stopped {
            start: start.id.clone(),
        })?
    };
    let line = format!("{} {}\n", start.id, start.state.name());
    caller.show(&Shown { start }, || line)
}

/// Ends the Agent's process. A failure leaves the Start's State as it is.
fn end(start: &Start, caller: &Caller<'_>) -> Result<(), Failure> {
    let not_ended = |why: &str| {
        Failure::new(
            Word::StopFailed,
            format!(
                "{} may still be running, and its State is unchanged: {why}.",
                start.id
            ),
        )
        .hint(format!("forge-crew show {}", start.id))
    };
    match (start.terminal, &start.workshop) {
        (Terminal::Headless, None) => {
            let Some(group) = start.place.process_group else {
                return Err(not_ended("crew does not know its process group"));
            };
            headless::end(&HostGroup(group), caller.limits.grace, caller.limits.killed)
                .map_err(|why| not_ended(&why))
        }
        // Closing the tab ends everything that runs in it.
        (Terminal::Herdr, None) => {
            let (Some(socket), Some(tab)) = (&start.place.herdr_socket, &start.place.herdr_tab)
            else {
                return Err(not_ended("crew does not know its herdr tab"));
            };
            let herdr = Herdr {
                socket: Path::new(socket),
            };
            herdr
                .close_tab(tab, Instant::now() + caller.limits.lookup)
                .map_err(|error| not_ended(&format!("herdr did not close its tab: {error}")))
        }
        // Headless in a workshop: the same signals inside, through `workshop exec`, with the
        // `workshop` program the CLI found at Start.
        (Terminal::Headless, Some(name)) => {
            let (Some(program), Some(project), Some(group)) = (
                &start.place.workshop_program,
                &start.place.project_folder,
                start.place.workshop_group,
            ) else {
                return Err(not_ended(
                    "crew does not know its process group in the workshop",
                ));
            };
            let workshop = Workshop {
                program: program.into(),
                name: name.clone(),
                project: project.into(),
                env: Some(caller.env.clone()),
                wait: caller.limits.workshop,
            };
            headless::end(
                &WorkshopGroup {
                    workshop: &workshop,
                    group,
                },
                caller.limits.grace,
                caller.limits.killed,
            )
            .map_err(|why| not_ended(&why))
        }
        _ => Err(Failure::new(
            Word::Unsupported,
            format!(
                "this forge-crew cannot stop {}, which runs in {}, yet.",
                start.id,
                super::show::place(start)
            ),
        )),
    }
}
