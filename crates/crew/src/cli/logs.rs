//! `forge-crew logs`: a headless Start's output, as the daemon serves it from its log.
use super::{Caller, Stopped};
use crate::{
    process,
    wire::starts::{LogPiece, Logs, Start},
};
use serde_json::json;

#[derive(clap::Args)]
pub(super) struct Args {
    /// A Start id, such as s12, or a Label for its latest Start
    #[arg(value_name = "START|LABEL")]
    selector: String,
    /// Keep printing what the Agent writes until its process group has gone
    #[arg(long)]
    follow: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let client = caller.client()?;
    let mut piece = client.call(&Logs {
        selector: args.selector,
        from: 0,
    })?;
    let id = piece.start.id.clone();
    if !args.follow {
        let mut text = String::new();
        while !piece.text.is_empty() {
            text.push_str(&piece.text);
            piece = client.call(&Logs {
                selector: id.clone(),
                from: piece.next,
            })?;
        }
        let json = json!({"start": id, "log": text});
        return caller.show(&json, || text.clone());
    }
    loop {
        if piece.text.is_empty() {
            if !runs(&piece.start) {
                return Ok(());
            }
            std::thread::sleep(caller.limits.follow);
        } else {
            print(caller, &piece)?;
        }
        // After the group has gone, one more look takes what it wrote last.
        piece = client.call(&Logs {
            selector: id.clone(),
            from: piece.next,
        })?;
    }
}

fn print(caller: &mut Caller<'_>, piece: &LogPiece) -> Result<(), Stopped> {
    caller.show(&json!({"start": piece.start.id, "log": piece.text}), || {
        piece.text.clone()
    })?;
    caller.stdout.flush()?;
    Ok(())
}

/// Whether the Start's headless process group still runs, as its leader shows: the same process
/// that was launched.
fn runs(start: &Start) -> bool {
    match (start.place.process_group, &start.place.process_started) {
        (Some(group), Some(started)) => start.state.is_running() && process::runs(group, started),
        _ => false,
    }
}
