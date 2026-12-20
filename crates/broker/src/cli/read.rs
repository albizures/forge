use super::{Caller, ROWS, Stopped, wait};
use crate::{
    clock,
    failure::{Failure, Word},
    identity::{Reader, Session, check_operator},
    ids,
    paths::printable,
    reference::{ConversationRef, MessageRef, Reference},
    wire::{
        Hinted,
        notices::Identity,
        read::{MarkRead, Message, PAGE, Page, Read, What},
    },
};
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    /// c4, or c4.2 to reprint one Message
    reference: String,

    /// Reprint from this Message of the Conversation on, and mark nothing read
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(i64).range(1..))]
    from: Option<i64>,

    /// Read any Conversation as the Operator, and mark nothing read (people only)
    #[arg(long)]
    operator: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    // None for a token holder, who is who its token says.
    let (reader, beside_token) = if args.operator {
        check_operator(caller.env)?;
        (Some(Reader::Operator), None)
    } else {
        let Identity {
            session,
            beside_token,
        } = Identity::from_env(caller.env)?;
        (session.map(Reader::Session), beside_token)
    };
    let what = what(args)?;
    let client = caller.client()?;
    let Hinted {
        takes_notices,
        answer: found,
    } = client.call(&Read {
        reader: reader.clone(),
        beside_token,
        what: what.clone(),
    })?;
    let Some((last, rest)) = print_page(&found, caller.stdout)? else {
        if let What::Unread(conversation) = what {
            writeln!(
                caller.stdout,
                "nothing unread in {conversation} (forge-broker read {conversation} --from 1 reprints all)"
            )?;
        }
        print_owed(&found.owed, reader.as_ref(), takes_notices, caller.stdout)?;
        return Ok(());
    };
    let MessageRef {
        conversation,
        number,
    } = last;
    if rest > 0 {
        match what {
            What::Unread(_) => writeln!(
                caller.stdout,
                "next: {rest} more unread, forge-broker read {conversation}"
            )?,
            What::From(_) | What::Message(_) | What::Stored(_) => writeln!(
                caller.stdout,
                "next: {rest} more, forge-broker read {conversation} --from {}{}",
                number + 1,
                match reader {
                    Some(Reader::Operator) => " --operator",
                    Some(Reader::Session(_)) | None => "",
                }
            )?,
        }
    }
    if rest == 0 {
        print_left_unread(
            &what,
            found.unread,
            reader.as_ref(),
            conversation,
            caller.stdout,
        )?;
        print_owed(&found.owed, reader.as_ref(), takes_notices, caller.stdout)?;
    }
    let session = match reader {
        Some(Reader::Operator) => return Ok(()),
        Some(Reader::Session(session)) => Some(session),
        None => None,
    };
    if let What::Unread(_) = what {
        // Printed first, so that a failure prints these again rather than losing them.
        caller.stdout.flush()?;
        client.call(&MarkRead {
            session,
            through: last,
        })?;
    }
    Ok(())
}

fn what(args: Args) -> Result<What, Failure> {
    // Printed by a send whose answer was lost.
    if args.from.is_none() && ids::is_uuid(&args.reference) {
        return Ok(What::Stored(args.reference));
    }
    match (Reference::parse(&args.reference)?, args.from) {
        // Having no Read Position, the Operator starts with the first.
        (Reference::Conversation(conversation), None) if args.operator => {
            Ok(What::From(MessageRef {
                conversation,
                number: 1,
            }))
        }
        (Reference::Conversation(conversation), None) => Ok(What::Unread(conversation)),
        (Reference::Conversation(conversation), Some(number)) => Ok(What::From(MessageRef {
            conversation,
            number,
        })),
        (Reference::Message(message), None) => Ok(What::Message(message)),
        (Reference::Message(message), Some(_)) => Err(Failure::new(
            Word::Usage,
            format!("--from goes with a Conversation, and {message} is a Message."),
        )),
    }
}

/// Prints a page of whole Messages. Returns the last one and how many come after it, unless there
/// are none at all.
fn print_page(found: &Page, out: &mut dyn Write) -> io::Result<Option<(MessageRef, usize)>> {
    let mut last = None;
    let mut bytes = 0;
    for (before, message) in found.messages.iter().enumerate() {
        let text = shown(message);
        bytes += text.len();
        if before > 0 && bytes > PAGE {
            break;
        }
        out.write_all(text.as_bytes())?;
        last = Some((message.reference, found.total.saturating_sub(before + 1)));
    }
    Ok(last)
}

/// Says that a reprint left the reader's unread Messages unread, and how to read them, lest it
/// take them for read: it is not given Notice of them again.
fn print_left_unread(
    what: &What,
    unread: usize,
    reader: Option<&Reader>,
    conversation: ConversationRef,
    out: &mut dyn Write,
) -> io::Result<()> {
    let reprinted = matches!(what, What::From(_) | What::Message(_) | What::Stored(_));
    if !reprinted || unread == 0 || matches!(reader, Some(Reader::Operator)) {
        return Ok(());
    }
    writeln!(
        out,
        "note: this marked nothing read, and you have {unread} unread in {conversation}\n\
         next: forge-broker read {conversation}"
    )
}

/// Prints which Requests the reader owes a Reply, and what to do about the first.
fn print_owed(
    owed: &[MessageRef],
    reader: Option<&Reader>,
    takes_notices: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    let vendor = match reader {
        // The Operator owes none.
        Some(Reader::Operator) => return Ok(()),
        Some(Reader::Session(session)) => Some(session),
        None => None,
    };
    let Some(first) = owed.first() else {
        return Ok(());
    };
    let vendor = Session::kind(vendor);
    let shown: Vec<String> = owed.iter().take(ROWS).map(ToString::to_string).collect();
    write!(out, "you owe a Reply to {}", shown.join(", "))?;
    if shown.len() < owed.len() {
        write!(out, " and {} more", owed.len() - shown.len())?;
    }
    let conversation = first.conversation;
    let answered = if takes_notices {
        "; you will be given Notice of the answer".to_owned()
    } else {
        let wait = wait::long(vendor, &conversation.to_string(), wait::SUGGESTED);
        format!(", then {wait}")
    };
    writeln!(
        out,
        "\nnext: do it, then forge-broker reply {first}; to ask first, forge-broker send {conversation}{answered}"
    )
}

/// A Message as it is printed. Every line of its Body is indented, and characters that could move
/// back over the indentation are escaped, so that none can imitate a header.
fn shown(message: &Message) -> String {
    let mut text = format!(
        "--- {}  {} from {}  {}\n",
        message.reference,
        message.kind,
        message.sender,
        clock::local(message.sent_at)
    );
    text.push_str(&indented(&message.body));
    text.push('\n');
    text
}

/// Text with every line indented, and no character that could move back over that.
pub(super) fn indented(body: &str) -> String {
    let mut text = String::new();
    for line in body.lines() {
        let parts: Vec<String> = line.split('\t').map(printable).collect();
        text.push_str("  ");
        text.push_str(&parts.join("\t"));
        text.push('\n');
    }
    text
}
