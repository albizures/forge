//! Storing Messages.
use super::{
    Abort, Store,
    agents::{self, Acting, Recipient},
    conversations,
    messages::{self, New, Stored},
};
use crate::{
    clock,
    failure::Failure,
    ids,
    reference::{ConversationRef, MessageRef},
    waits::Waits,
    wire::{
        send::{Send, Sent, Target},
        sighting::Sighting,
    },
};
use rusqlite::Transaction;

impl Store {
    pub(crate) fn send(&self, request: &Send, waits: &Waits) -> Result<Sent, Failure> {
        let conversation_id = ids::uuid().map_err(super::no_randomness)?;
        let now = clock::now();
        let sent = self.command(&request.session, now, |transaction| {
            let sender = agents::registered(transaction, &request.session, now)?;
            if let Some(stored) = messages::stored(transaction, &request.id)? {
                return result_of(stored, request, &sender, transaction);
            }
            let to = match &request.target {
                Target::Name(name) => opening(transaction, &sender.agent, name, &conversation_id)?,
                Target::Conversation(conversation) => {
                    continuing(transaction, &sender.agent, *conversation)?
                }
            };
            let new = New {
                id: &request.id,
                message: to.message,
                kind: request.kind(),
                sender: &sender,
                recipient: &to.recipient,
                body: &request.body,
                sent_at: now,
                unread: to.unread,
            };
            new.insert(transaction)?;
            let attention = new.attention(waits);
            Ok(Sent {
                message: to.message,
                recipient: to.recipient.name,
                attention,
                sighting: Sighting::Unknown,
                unread: to.unread,
                opened_beside: to.opened_beside,
            })
        })?;
        tracing::info!(
            message = request.id,
            reference = %sent.message,
            bytes = request.body.as_str().len(),
            "sent"
        );
        Ok(sent)
    }
}

/// Where a Message goes.
struct Destination {
    message: MessageRef,
    recipient: Recipient,
    unread: i64,
    opened_beside: Option<Vec<ConversationRef>>,
}

fn opening(
    transaction: &Transaction<'_>,
    sender: &str,
    name: &str,
    id: &str,
) -> Result<Destination, Abort> {
    let recipient = agents::named(transaction, name)?;
    if recipient == sender {
        return Err(Failure::refused("you cannot send to yourself.").into());
    }
    let others = conversations::shared(transaction, sender, &recipient)?;
    let conversation = conversations::open(transaction, id, [sender, &recipient])?;
    Ok(Destination {
        message: MessageRef {
            conversation,
            number: 1,
        },
        recipient: agents::recipient(transaction, recipient)?,
        unread: 0,
        opened_beside: Some(others),
    })
}

fn continuing(
    transaction: &Transaction<'_>,
    sender: &str,
    conversation: ConversationRef,
) -> Result<Destination, Abort> {
    let last = conversations::last(transaction, conversation)?;
    conversations::position(transaction, conversation, sender)?;
    Ok(Destination {
        message: MessageRef {
            conversation,
            number: last + 1,
        },
        recipient: conversations::recipient(transaction, conversation, sender)?,
        unread: conversations::unread(transaction, conversation, sender)?,
        opened_beside: None,
    })
}

/// Gives the original result to a repeated request, and refuses a different one.
fn result_of(
    stored: Stored,
    request: &Send,
    sender: &Acting,
    transaction: &Transaction<'_>,
) -> Result<Sent, Abort> {
    let opened = stored.message.number == 1;
    let same_target = match &request.target {
        Target::Name(name) => opened && *name == stored.recipient_name,
        Target::Conversation(conversation) => {
            !opened && *conversation == stored.message.conversation
        }
    };
    stored.check(sender, request.kind(), &request.body, same_target)?;
    let opened_beside = if opened {
        let mut others = conversations::shared(transaction, &sender.agent, &stored.recipient)?;
        others.retain(|other| other.0 < stored.message.conversation.0);
        Some(others)
    } else {
        None
    };
    Ok(Sent {
        message: stored.message,
        attention: stored.attention(),
        sighting: Sighting::Unknown,
        recipient: stored.recipient_name,
        unread: stored.unread,
        opened_beside,
    })
}
