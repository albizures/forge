//! Retiring the Participant that holds a Name. The Operator's only.
use super::{Caller, Stopped};
use crate::{failure::Failure, identity::check_operator, name::Name, wire::retire::Retire};

#[derive(clap::Args)]
pub(super) struct Args {
    /// The Name of the Participant to Retire
    name: String,

    /// Retire as the Operator (people only); retire needs it
    #[arg(long)]
    operator: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let Args { name, operator } = args;
    if !operator {
        return Err(Failure::refused("retire is the Operator's, and needs --operator.").into());
    }
    check_operator(caller.env)?;
    // Checked here too, so that nothing is sent that the daemon would refuse.
    Name::parse(&name)?;
    let retired = caller.client()?.call(&Retire { name })?;
    writeln!(caller.stdout, "Retired {}; the Name is free", retired.name)?;
    Ok(())
}
