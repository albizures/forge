use super::{Caller, ROWS, Stopped, text::Source};
use crate::{
    failure::Failure,
    identity::Session,
    ids,
    reference::{ConversationRef, Reference},
    wire::send::{Send, Target},
};
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    /// A Name opens a new Conversation; c4 continues one
    to: String,

    /// Ask for a Reply
    #[arg(long)]
    request: bool,

    #[command(flatten)]
    text: Source,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::from_env(caller.env)?;
    let target = match Reference::find(&args.to) {
        Some(Reference::Conversation(conversation)) => Target::Conversation(conversation),
        Some(Reference::Message(message)) => {
            return Err(Failure::refused(format!(
                "{message} is a Message. To continue its Conversation: broker send {}",
                message.conversation
            ))
            .into());
        }
        None => Target::Name(args.to),
    };
    let body = args.text.read(caller)?;
    let sent = caller.client()?.call(&Send {
        id: ids::for_message()?,
        session,
        target,
        request: args.request,
        body,
    })?;
    write!(caller.stdout, "sent {} to {}", sent.message, sent.recipient)?;
    if args.request {
        write!(caller.stdout, " as a Request")?;
    }
    let conversation = sent.message.conversation;
    match sent.opened_beside {
        Some(others) => {
            writeln!(caller.stdout, ", opening Conversation {conversation}")?;
            if !others.is_empty() {
                writeln!(
                    caller.stdout,
                    "note: you also share {} with {}; to continue one, send to it instead of the Name.",
                    list(&others),
                    sent.recipient
                )?;
            }
        }
        None => writeln!(caller.stdout)?,
    }
    print_recipient(&sent.recipient, sent.recipient_had_session, caller.stdout)?;
    if sent.unread > 0 {
        writeln!(
            caller.stdout,
            "next: broker read {conversation} ({} unread)",
            sent.unread
        )?;
    }
    Ok(())
}

/// Says what is known of the Recipient that may keep it from seeing a Message.
pub(super) fn print_recipient(
    name: &str,
    had_session: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    if had_session {
        return Ok(());
    }
    writeln!(
        out,
        "note: {name} has no current Session; this is stored for one that continues {name}."
    )
}

/// Names the latest, as many as a list has rows.
fn list(conversations: &[ConversationRef]) -> String {
    let earlier = conversations.len().saturating_sub(ROWS);
    let latest: Vec<String> = conversations[earlier..]
        .iter()
        .map(ToString::to_string)
        .collect();
    match earlier {
        0 => latest.join(", "),
        _ => format!("{} and {earlier} earlier", latest.join(", ")),
    }
}
