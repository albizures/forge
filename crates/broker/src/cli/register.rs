use super::{Caller, Stopped};
use crate::{failure::Failure, identity::Session, wire::register::Register};

#[derive(clap::Args)]
pub(super) struct Args {
    /// The Name to take; generated if omitted
    #[arg(long)]
    name: Option<String>,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::from_env(caller.env)?;
    let directory = caller
        .directory
        .as_ref()
        .ok_or_else(|| Failure::refused("the current directory cannot be read."))?;
    let registered = caller.client()?.call(&Register {
        session,
        directory: directory.to_string_lossy().into_owned(),
        name: args.name,
    })?;
    if registered.already {
        writeln!(caller.stdout, "registered as {} (already)", registered.name)?;
    } else {
        writeln!(caller.stdout, "registered as {}", registered.name)?;
        writeln!(caller.stdout, "next: broker inbox")?;
    }
    Ok(())
}
