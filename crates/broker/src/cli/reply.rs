use super::{Caller, Stopped, send::print_recipient, text::Source};
use crate::{
    body, call::Outcome, failure::Failure, identity::Session, ids, reference::Reference,
    wire::reply::Reply,
};

#[derive(clap::Args)]
pub(super) struct Args {
    /// The Request to answer, such as c4.1
    request: String,

    /// The Request failed or is declined
    #[arg(long)]
    failed: bool,

    #[command(flatten)]
    text: Source,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::unless_token(caller.env)?;
    let request = match Reference::parse(&args.request)? {
        Reference::Message(message) => message,
        Reference::Conversation(conversation) => {
            return Err(Failure::refused(format!(
                "{conversation} is a Conversation; name the Request in it, such as {conversation}.1."
            ))
            .into());
        }
    };
    let outcome = if args.failed {
        Outcome::Failed
    } else {
        Outcome::Ok
    };
    let body = args.text.read(body::BODY, caller)?;
    let replied = caller.client()?.call(&Reply {
        id: ids::make()?,
        session,
        request,
        outcome,
        body,
    })?;
    writeln!(
        caller.stdout,
        "replied {} to {request} ({outcome}); this is final",
        replied.message
    )?;
    print_recipient(
        &replied.recipient,
        replied.attention,
        &replied.sighting,
        caller.stdout,
    )?;
    writeln!(caller.stdout, "next: forge-broker inbox")?;
    Ok(())
}
