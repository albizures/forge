//! Settling Calls.
use super::{
    Abort, Attending, Store, conversations,
    inbox::preview,
    messages::{self, New},
    participants,
};
use crate::{
    call::{Kind, Outcome},
    clock,
    failure::Failure,
    identity::Session,
    paths::printable,
    reference::MessageRef,
    wire::reply::{Replied, Reply},
};
use rusqlite::{OptionalExtension, Transaction};

impl Store {
    pub(crate) fn reply(
        &self,
        request: &Reply,
        session: &Session,
        attending: &Attending<'_>,
    ) -> Result<Replied, Failure> {
        let now = clock::now()?;
        let kind = Kind::Reply {
            to: request.request,
            outcome: request.outcome,
        };
        let replied = self.command(session, now, |transaction| {
            let replier = participants::registered(transaction, session, now)?;
            if let Some(stored) = messages::stored(transaction, &request.id)? {
                stored.check(&replier, kind, &request.body, true)?;
                return Ok(Replied {
                    message: stored.message,
                    attention: stored.attention(),
                    recipient: stored.recipient_name,
                });
            }
            let conversation = request.request.conversation;
            let last = conversations::last(transaction, conversation)?;
            conversations::position(transaction, conversation, &replier.participant)?;
            check_open(transaction, request.request, &replier.participant)?;
            let recipient =
                conversations::recipient(transaction, conversation, &replier.participant)?;
            let unread = conversations::unread(transaction, conversation, &replier.participant)?;
            if unread > 0 {
                return Err(Failure::refused(format!(
                    "you have {unread} unread in {conversation}, which may change your Reply."
                ))
                .next(format!("forge-broker read {conversation}"))
                .into());
            }
            let message = MessageRef {
                conversation,
                number: last + 1,
            };
            let new = New {
                id: &request.id,
                message,
                kind,
                sender: &replier,
                recipient: &recipient,
                body: &request.body,
                sent_at: now,
                unread,
            };
            new.insert(transaction)?;
            let attention = new.attention(attending);
            Ok(Replied {
                message,
                recipient: recipient.name,
                attention,
            })
        })?;
        tracing::info!(
            message = request.id,
            reference = %replied.message,
            request = %request.request,
            outcome = request.outcome.as_str(),
            bytes = request.body.as_str().len(),
            "replied"
        );
        Ok(replied)
    }
}

/// Refuses anything but another's Request that has no Reply from this Participant yet.
fn check_open(
    transaction: &Transaction<'_>,
    request: MessageRef,
    replier: &str,
) -> Result<(), Abort> {
    let conversation = request.conversation;
    let found = messages::find(transaction, request)?;
    if found.kind != Kind::Request {
        return Err(Failure::refused(format!("{request} is not a Request."))
            .next(format!("to answer it, forge-broker send {conversation}"))
            .into());
    }
    if found.sender == replier {
        return Err(Failure::refused(format!("{request} is your own Request.")).into());
    }
    let first: Option<(i64, Outcome, String)> = transaction
        .query_row(
            "SELECT number, outcome, body FROM messages WHERE answers = ?1 AND sender = ?2",
            (&found.id, replier),
            |row| {
                Ok((
                    row.get(0)?,
                    participants::parsed(row, 1, Outcome::parse)?,
                    row.get(2)?,
                ))
            },
        )
        .optional()?;
    match first {
        Some((number, outcome, body)) => Err(Failure::refused(format!(
            "{request} already has its Reply, {conversation}.{number} ({outcome}): \"{}\"",
            printable(&preview(&body))
        ))
        .next(format!(
            "forge-broker read {conversation}.{number} prints it; to correct it, forge-broker send {conversation}"
        ))
        .into()),
        None => Ok(()),
    }
}
