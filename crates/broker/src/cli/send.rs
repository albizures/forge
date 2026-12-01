use super::{Caller, ROWS, Stopped, text::Source};
use crate::{
    failure::Failure,
    identity::Session,
    ids,
    reference::{ConversationRef, Reference},
    wire::send::{Send, Target},
};

#[derive(clap::Args)]
pub(super) struct Args {
    /// A Name opens a new Conversation; c4 continues one
    to: String,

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
    let id = ids::uuid()
        .map_err(|error| Failure::refused(format!("no identifier could be made ({error}).")))?;
    let sent = caller.client()?.call(&Send {
        id,
        session,
        target,
        body,
    })?;
    write!(caller.stdout, "sent {} to {}", sent.message, sent.recipient)?;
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
    if sent.unread > 0 {
        writeln!(
            caller.stdout,
            "next: broker read {conversation} ({} unread)",
            sent.unread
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
