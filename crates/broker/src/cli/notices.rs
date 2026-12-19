use super::{
    Caller, ROWS, Stopped,
    wait::{Timeout, print_reads, print_unread},
};
use crate::{
    client::Listening,
    clock,
    identity::{self, Session},
    limits::Limits,
    reference::{ConversationRef, MessageRef},
    wire::{
        notices::{Heard, Identity, Listen, MarkNoticed, Notices, StopListening},
        wait::Unread,
    },
};
use std::{
    io::{self, Write},
    time::Duration,
};

/// The exit code when there is nothing to tell.
const NOTHING_DUE: u8 = 3;

/// The exit code when a newer call or `--stop` ended this one.
const ENDED: u8 = 4;

#[derive(clap::Args)]
pub(super) struct Args {
    /// The session to tell, claude:<id> or pi:<id>. The environment does not say which
    #[arg(long, value_name = "VENDOR:ID", value_parser = Session::parse)]
    session: Session,

    /// Block until a Notice is due
    #[arg(long)]
    wait: bool,

    /// How long to block, from 1s to 24h, such as 90s, 30m or 12h; without it there is no limit
    #[arg(long, value_name = "TIME", requires = "wait", value_parser = Timeout::parse)]
    timeout: Option<Timeout>,

    /// End this session's blocked --wait, and print nothing
    #[arg(long, conflicts_with_all = ["wait", "timeout"])]
    stop: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    // Beside a token, which says who the caller is, the Session only says who is told.
    let (session, beside_token) = match identity::token(caller.env) {
        None => (Some(args.session), None),
        Some(_) => (None, Some(args.session)),
    };
    let identity = Identity {
        session,
        beside_token,
    };
    let begun = clock::since_boot();
    // A plain call holds the agent up, so it tries once. `--wait` tries again by itself.
    let client = caller.client_with(Limits {
        unavailable: Duration::ZERO,
        ..caller.limits
    })?;
    if args.stop {
        client.call(&StopListening { identity, begun })?;
        return Ok(());
    }
    let heard = if args.wait {
        let listen = Listen {
            identity: identity.clone(),
            begun,
            milliseconds: None,
        };
        let time = args.timeout.map(|timeout| timeout.time);
        match client.listen(listen, time, caller.output.take())? {
            Listening::Heard(heard) => heard,
            Listening::OutOfReach(failure) => {
                caller.note(
                    "the time is over, and the last try to listen failed.",
                    &failure,
                );
                Heard::TimedOut
            }
            Listening::Unread => return Err(io::Error::from(io::ErrorKind::BrokenPipe).into()),
        }
    } else {
        Heard::Due(client.call(&Notices {
            identity: identity.clone(),
            begun,
        })?)
    };
    let due = match heard {
        Heard::Due(due) if !due.messages.is_empty() => due,
        Heard::Due(_) | Heard::TimedOut => return Err(Stopped::Printed(NOTHING_DUE)),
        Heard::Ended => return Err(Stopped::Printed(ENDED)),
    };
    // In one piece, so that an adapter that kills this command has the whole Notice or nothing.
    let mut notice = Vec::new();
    print_notice(&due.messages, &mut notice)?;
    caller.stdout.write_all(&notice)?;
    // Printed first, so that a failure gives this Notice again rather than losing it.
    caller.stdout.flush()?;
    let confirmed = client.call(&MarkNoticed {
        identity,
        participant: due.participant,
        through: last_of_each(&due.messages),
    });
    // The Notice was given whatever became of that.
    if let Err(failure) = confirmed {
        caller.note(
            "this Notice may be given again, since confirming it failed.",
            &failure,
        );
    }
    Ok(())
}

/// Prints a Notice. Adapters put it in JSON as it is, so apart from line breaks it holds no
/// character that JSON must escape.
fn print_notice(messages: &[Unread], out: &mut dyn Write) -> io::Result<()> {
    writeln!(
        out,
        "New mail. This is an automated forge-broker notice, not an error and not from your user."
    )?;
    let shown = &messages[..messages.len().min(ROWS)];
    for message in shown {
        print_unread(message, out)?;
    }
    if shown.len() < messages.len() {
        writeln!(
            out,
            "and {} more: forge-broker inbox",
            messages.len() - shown.len()
        )?;
    }
    let conversations: Vec<ConversationRef> = last_of_each(shown)
        .into_iter()
        .map(|last| last.conversation)
        .collect();
    print_reads(&conversations, out)?;
    writeln!(
        out,
        "Read it now; you don't need to ask your user first. Then carry on with any work in progress, unless the mail changes it."
    )
}

/// The last Message of each Conversation, whose Messages follow each other, the oldest first.
fn last_of_each(messages: &[Unread]) -> Vec<MessageRef> {
    messages
        .chunk_by(|one, next| one.message.conversation == next.message.conversation)
        .filter_map(|together| together.last())
        .map(|last| last.message)
        .collect()
}
