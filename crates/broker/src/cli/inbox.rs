use super::{Caller, ROWS, Stopped, wait};
use crate::{
    clock,
    identity::Session,
    paths::printable,
    wire::{
        Hinted,
        inbox::{Inbox, Listed, OpenCall, UnreadConversation},
        notices::Identity,
    },
};
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    /// List all rows
    #[arg(long)]
    all: bool,

    /// List Requests whose Recipient is Retired too
    #[arg(long)]
    retired: bool,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let identity = Identity::from_env(caller.env)?;
    let vendor = Session::kind(identity.session.as_ref());
    let Hinted {
        takes_notices,
        answer: listed,
    } = caller.client()?.call(&Inbox { identity })?;
    let Listed {
        name,
        unread,
        owed,
        awaited,
    } = listed;
    let out = &mut *caller.stdout;
    if takes_notices {
        writeln!(
            out,
            "you are {name}, and take Notices: new mail will wake you\n"
        )?;
    } else {
        writeln!(out, "you are {name}\n")?;
    }
    let rows: Vec<Cells> = unread.iter().map(unread_row).collect();
    print(
        "unread",
        ", see with: forge-broker read <conversation>",
        &rows,
        args.all,
        out,
    )?;
    writeln!(out)?;
    let rows: Vec<Cells> = owed.iter().map(owed_row).collect();
    print(
        "you owe a Reply",
        ", with: forge-broker reply <request>",
        &rows,
        args.all,
        out,
    )?;
    writeln!(out)?;
    let (unanswerable, awaited): (Vec<_>, Vec<_>) =
        awaited.into_iter().partition(|call| call.other_retired);
    let rows: Vec<Cells> = awaited.iter().map(call_row).collect();
    let what_to_do = if takes_notices {
        ": you will be given Notice of it".to_owned()
    } else {
        format!(
            ", with: {}",
            wait::long(vendor, "<request>", wait::SUGGESTED)
        )
    };
    print("you await a Reply", &what_to_do, &rows, args.all, out)?;
    if !unanswerable.is_empty() && !args.retired {
        writeln!(
            out,
            "  and {} whose Recipient is Retired; add --retired",
            unanswerable.len()
        )?;
    }
    if unanswerable.is_empty() || !args.retired {
        return Ok(());
    }
    let rows: Vec<Cells> = unanswerable.iter().map(call_row).collect();
    writeln!(out)?;
    print(
        "will not be answered, as the Recipient is Retired",
        "; the full text: forge-broker read <request>",
        &rows,
        true,
        out,
    )?;
    Ok(())
}

/// What it is about, the other Participant, and the rest.
type Cells = [String; 3];

fn unread_row(row: &UnreadConversation) -> Cells {
    [
        row.conversation.to_string(),
        row.sender.clone(),
        format!("{} unread  \"{}\"", row.count, printable(&row.preview)),
    ]
}

fn call_row(call: &OpenCall) -> Cells {
    [
        call.request.to_string(),
        call.other.clone(),
        format!(
            "{}  \"{}\"",
            clock::local(call.sent_at),
            printable(&call.preview)
        ),
    ]
}

fn owed_row(call: &OpenCall) -> Cells {
    let mut cells = call_row(call);
    if call.unread {
        cells[2].push_str("  [unread]");
    }
    cells
}

/// Prints a list, and what to do about it if there is something in it.
fn print(
    title: &str,
    what_to_do: &str,
    rows: &[Cells],
    all: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(out, "{title}: none");
    }
    writeln!(out, "{title}{what_to_do}")?;
    let shown = if all {
        rows
    } else {
        &rows[..rows.len().min(ROWS)]
    };
    let widest = |column: usize| {
        let lengths = shown.iter().map(|cells| cells[column].len());
        lengths.max().unwrap_or_default()
    };
    let (references, names) = (widest(0), widest(1));
    for [reference, name, rest] in shown {
        writeln!(out, "  {reference:<references$}  {name:<names$}  {rest}")?;
    }
    if shown.len() < rows.len() {
        writeln!(out, "  and {} more; add --all", rows.len() - shown.len())?;
    }
    Ok(())
}
