use super::{Caller, Stopped, read::indented};
use crate::{clock, identity::Session, wire::spawn::Instructions};

#[derive(clap::Args)]
pub(super) struct Args {}

pub(super) fn run(_: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::from_env(caller.env)?;
    let given = caller.client()?.call(&Instructions { session })?;
    writeln!(
        caller.stdout,
        "--- Instructions from the Operator  {}\n{}",
        clock::local(given.at),
        indented(&given.instructions)
    )?;
    Ok(())
}
