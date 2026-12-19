use super::{
    Caller, ROWS, Stopped,
    wait::{print_reads, print_unread},
};
use crate::{
    identity::{self, Session},
    reference::{ConversationRef, MessageRef},
    wire::{
        notices::{MarkNoticed, Notices},
        wait::Unread,
    },
};
use std::io::{self, Write};

/// The exit code when there is nothing to tell.
const NOTHING_DUE: u8 = 3;

#[derive(clap::Args)]
pub(super) struct Args {
    /// The session to tell, claude:<id> or pi:<id>. The environment does not say which
    #[arg(long, value_name = "VENDOR:ID", value_parser = Session::parse)]
    session: Session,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    // Beside a token, which says who the caller is, the Session only says who is told.
    let (session, beside_token) = match identity::token(caller.env) {
        None => (Some(args.session), None),
        Some(_) => (None, Some(args.session)),
    };
    let client = caller.client()?;
    let due = client.call(&Notices {
        session: session.clone(),
        beside_token: beside_token.clone(),
    })?;
    if due.messages.is_empty() {
        return Err(Stopped::Printed(NOTHING_DUE));
    }
    print_notice(&due.messages, caller.stdout)?;
    // Printed first, so that a failure gives this Notice again rather than losing it.
    caller.stdout.flush()?;
    // The Notice was given whatever becomes of this. A refusal is in the daemon's log.
    let _ = client.call(&MarkNoticed {
        session,
        beside_token,
        participant: due.participant,
        through: last_of_each(&due.messages),
    });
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
