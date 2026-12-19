use super::{Caller, ROWS, Stopped, text::Source, wait};
use crate::{
    body, clock,
    failure::Failure,
    identity::Session,
    ids,
    reference::{ConversationRef, Reference},
    wire::{
        Hinted,
        notices::Identity,
        send::{Attention, Send, Target},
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
    let identity = Identity::from_env(caller.env)?;
    let vendor = Session::kind(identity.session.as_ref());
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
    let Hinted {
        takes_notices,
        answer: sent,
    } = caller.client()?.call(&Send {
        id: ids::make()?,
        identity,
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
    print_recipient(&sent.recipient, sent.attention, caller.stdout)?;
    let mut next = Vec::new();
    if sent.unread > 0 {
        next.push(format!(
            "forge-broker read {conversation} ({} unread)",
            sent.unread
        ));
    }
    if args.request && sent.attention != Attention::NoSession {
        let wait = wait::long(vendor, &sent.message.to_string(), wait::SUGGESTED);
        next.push(if takes_notices {
            format!(
                "nothing to wait for; you will be given Notice of the Reply. To hear also if none comes: {wait}"
            )
        } else {
            wait
        });
    }
    if !next.is_empty() {
        let between = if takes_notices {
            ". Beyond that, "
        } else {
            ", then "
        };
        writeln!(caller.stdout, "next: {}", next.join(between))?;
    }
    Ok(())
}

/// Says what is known of the Recipient that may keep it from seeing a Message.
pub(super) fn print_recipient(
    name: &str,
    attention: Attention,
    out: &mut dyn Write,
) -> io::Result<()> {
    match attention {
        Attention::NoSession => writeln!(
            out,
            "note: {name} has no current Session; this is stored for one that continues {name}."
        ),
        Attention::Waiting => writeln!(out, "{name} is waiting for this."),
        Attention::Listening => writeln!(out, "{name} is being given Notice of this now."),
        Attention::Busy { last_checked } => writeln!(
            out,
            "{name} is probably busy: it last checked for Notices at {}, and should be given Notice of this when it next does.",
            clock::local(last_checked)
        ),
        Attention::NoNotices => writeln!(
            out,
            "{name} is not waiting and takes no Notices; it will see this only when it next checks."
        ),
        Attention::Unknown => writeln!(out, "unknown whether {name} was waiting for this."),
    }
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
