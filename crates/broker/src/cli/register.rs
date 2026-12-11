use super::{Caller, Stopped};
use crate::{
    clock,
    failure::Failure,
    identity::Session,
    ids,
    wire::register::{Change, Previous, Register, Wanted},
};
use std::io::{self, Write};

#[derive(clap::Args)]
#[group(multiple = false)]
pub(super) struct Args {
    /// The Name to take; generated if omitted
    #[arg(long)]
    name: Option<String>,

    /// Become the existing Participant with this Name, as after /clear
    #[arg(long = "continue", value_name = "NAME")]
    continued: Option<String>,

    /// Retire the Participant with this Name and take the Name for a new one
    #[arg(long, value_name = "NAME")]
    replace: Option<String>,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::unless_token(caller.env)?;
    let directory = caller
        .directory
        .as_ref()
        .ok_or_else(|| Failure::refused("the current directory cannot be read."))?;
    let wanted = match (args.continued, args.replace) {
        (Some(name), _) => Wanted::Continue(name),
        (None, Some(name)) => Wanted::Replace(name),
        (None, None) => Wanted::New(args.name),
    };
    let registered = caller.client()?.call(&Register {
        id: ids::make()?,
        session,
        directory: directory.to_string_lossy().into_owned(),
        wanted,
    })?;
    let (name, out) = (registered.name, &mut *caller.stdout);
    match registered.change {
        Change::Already => {
            writeln!(out, "registered as {name} (already)")?;
            return Ok(());
        }
        Change::New => writeln!(out, "registered as {name}")?,
        Change::Continued(previous) => {
            writeln!(out, "registered as {name}, continuing it")?;
            lost(out, previous, "displaced")?;
        }
        Change::Replaced(previous) => {
            writeln!(
                out,
                "registered as {name}, a new Participant; the old {name} is Retired"
            )?;
            lost(out, previous, "unregistered")?;
        }
    }
    if let Some(left) = registered.left {
        writeln!(out, "{left} keeps its Name and has no current Session")?;
    }
    writeln!(out, "next: forge-broker inbox")?;
    Ok(())
}

/// Names the Session that lost the Name, and when it was last seen.
fn lost(out: &mut dyn Write, previous: Option<Previous>, now: &str) -> io::Result<()> {
    let Some(Previous { session, last_seen }) = previous else {
        return Ok(());
    };
    writeln!(
        out,
        "Session {session} is {now} (last seen {})",
        clock::local(last_seen)
    )
}
