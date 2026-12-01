use super::{Caller, ROWS, Stopped};
use crate::{
    identity::Session,
    paths::printable,
    wire::inbox::{Inbox, UnreadConversation},
};
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    /// List all rows
    #[arg(long)]
    all: bool,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::from_env(caller.env)?;
    let listed = caller.client()?.call(&Inbox { session })?;
    writeln!(caller.stdout, "you are {}\n", listed.name)?;
    print_unread(&listed.unread, args.all, caller.stdout)?;
    Ok(())
}

fn print_unread(rows: &[UnreadConversation], all: bool, out: &mut dyn Write) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(out, "unread: none");
    }
    writeln!(out, "unread, see with: broker read <conversation>")?;
    let shown = if all {
        rows
    } else {
        &rows[..rows.len().min(ROWS)]
    };
    let widest = |length: fn(&UnreadConversation) -> usize| {
        shown.iter().map(length).max().unwrap_or_default()
    };
    let references = widest(|row| row.conversation.to_string().len());
    let senders = widest(|row| row.sender.len());
    for row in shown {
        writeln!(
            out,
            "  {:<references$}  {:<senders$}  {} unread  \"{}\"",
            row.conversation.to_string(),
            row.sender,
            row.count,
            printable(&row.preview)
        )?;
    }
    if shown.len() < rows.len() {
        writeln!(out, "  and {} more; add --all", rows.len() - shown.len())?;
    }
    Ok(())
}
