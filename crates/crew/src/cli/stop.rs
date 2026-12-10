//! `forge-crew stop`: the daemon gives the Running Start's Place handle, the CLI ends its Agent's
//! process and has the daemon record the Start stopped. It never ends the Agent's Principal.
use super::{Caller, Stopped};
use crate::{
    failure::{Failure, Word},
    headless::{self, HostGroup},
    kind::Terminal,
    wire::starts::{self, Shown, Start, State, StopHandle},
};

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
