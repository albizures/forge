use super::{Caller, ROWS, Stopped, text::Source, wait};
use crate::{
    body, clock,
    failure::Failure,
    identity::Session,
    ids,
    reference::{ConversationRef, Reference},
    wire::{
        send::{Attention, Send, Target},
        sighting::Sighting,
    },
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
    let session = Session::unless_token(caller.env)?;
    let vendor = Session::kind(session.as_ref());
    let target = match Reference::find(&args.to) {
        Some(Reference::Conversation(conversation)) => Target::Conversation(conversation),
        Some(Reference::Message(message)) => {
            return Err(Failure::refused(format!(
                "{message} is a Message. To continue its Conversation: forge-broker send {}",
                message.conversation
            ))
            .into());
        }
        None => Target::Name(args.to),
    };
    let body = args.text.read(body::BODY, caller)?;
    let sent = caller.client()?.call(&Send {
        id: ids::make()?,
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
    print_recipient(
        &sent.recipient,
        sent.attention,
        &sent.sighting,
        caller.stdout,
    )?;
    let mut next = Vec::new();
    if sent.unread > 0 {
        next.push(format!(
            "forge-broker read {conversation} ({} unread)",
            sent.unread
        ));
    }
    let cannot_answer =
        sent.attention == Attention::NoSession || matches!(sent.sighting, Sighting::Ended { .. });
    if args.request && !cannot_answer {
        next.push(wait::long(vendor, &sent.message.to_string()));
    }
    if !next.is_empty() {
        writeln!(caller.stdout, "next: {}", next.join(", then "))?;
    }
    Ok(())
}

/// Says what is known of the Recipient that may keep it from seeing a Message.
pub(super) fn print_recipient(
    name: &str,
    attention: Attention,
    sighting: &Sighting,
    out: &mut dyn Write,
) -> io::Result<()> {
    if let Sighting::Ended { last_seen } = sighting {
        return writeln!(
            out,
            "{name} has Ended (last seen {}); this is stored for when that Session returns, or another continues {name}.",
            clock::local(*last_seen)
        );
    }
    match attention {
        Attention::NoSession => writeln!(
            out,
            "note: {name} has no current Session; this is stored for one that continues {name}."
        ),
        Attention::Waiting => writeln!(out, "{name} is waiting for this."),
        Attention::NotWaiting => writeln!(
            out,
            "{name} is not waiting right now; it will see this when it next checks."
        ),
        Attention::Unknown => writeln!(out, "unknown whether {name} was waiting for this."),
    }?;
    if let Sighting::NotFound { since } = sighting {
        writeln!(
            out,
            "note: {name} was not found in herdr at {}; unknown whether it has Ended.",
            clock::local(*since)
        )?;
    }
    Ok(())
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
