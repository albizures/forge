//! Storing Messages.
use super::{Abort, Store, agents, conversations};
use crate::{
    clock,
    failure::Failure,
    ids,
    reference::{ConversationRef, MessageRef},
    wire::send::{Send, Sent, Target},
};
use rusqlite::{OptionalExtension, Transaction};

impl Store {
    pub(crate) fn send(&self, request: &Send) -> Result<Sent, Failure> {
        let conversation_id = ids::uuid().map_err(super::no_randomness)?;
        let now = clock::now();
        let sent = self.write(|transaction| {
            let sender = agents::registered(transaction, &request.session, now)?;
            if let Some(stored) = stored(transaction, &request.id)? {
                return stored.result_for(request, &sender.agent, transaction);
            }
            let to = match &request.target {
                Target::Name(name) => opening(transaction, &sender.agent, name, &conversation_id)?,
                Target::Conversation(conversation) => {
                    continuing(transaction, &sender.agent, *conversation)?
                }
            };
            transaction.execute(
                "INSERT INTO messages
                     (id, conversation, number, sender, session, body, sent_at, sender_unread)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                (
                    &request.id,
                    to.message.conversation.0,
                    to.message.number,
                    &sender.agent,
                    sender.session,
                    request.body.as_str(),
                    now,
                    to.unread,
                ),
            )?;
            transaction.execute(
                "INSERT INTO recipients (message, conversation, agent_id) VALUES (?1, ?2, ?3)",
                (&request.id, to.message.conversation.0, &to.recipient),
            )?;
            Ok(Sent {
                message: to.message,
                recipient: to.name,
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
    /// The Recipient and its Name.
    recipient: String,
    name: String,
    unread: i64,
    opened_beside: Option<Vec<ConversationRef>>,
}

fn opening(
    transaction: &Transaction<'_>,
    sender: &str,
    name: &str,
    id: &str,
) -> Result<Destination, Abort> {
    let recipient = agents::holder(transaction, name)?;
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
        recipient,
        name: name.to_owned(),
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
    let (recipient, name) = conversations::peer(transaction, conversation, sender)?;
    Ok(Destination {
        message: MessageRef {
            conversation,
            number: last + 1,
        },
        recipient,
        name,
        unread: conversations::unread(transaction, conversation, sender)?,
        opened_beside: None,
    })
}

/// A Message that an earlier attempt stored.
struct Stored {
    message: MessageRef,
    sender: String,
    body: String,
    unread: i64,
    recipient: String,
    recipient_name: String,
}

fn stored(transaction: &Transaction<'_>, id: &str) -> rusqlite::Result<Option<Stored>> {
    transaction
        .query_row(
            "SELECT messages.conversation, number, sender, body, sender_unread, agents.id, name
             FROM messages
             JOIN recipients ON recipients.message = messages.id
             JOIN agents ON agents.id = recipients.agent_id
             WHERE messages.id = ?1",
            [id],
            |row| {
                Ok(Stored {
                    message: MessageRef {
                        conversation: ConversationRef(row.get(0)?),
                        number: row.get(1)?,
                    },
                    sender: row.get(2)?,
                    body: row.get(3)?,
                    unread: row.get(4)?,
                    recipient: row.get(5)?,
                    recipient_name: row.get(6)?,
                })
            },
        )
        .optional()
}

impl Stored {
    /// Gives the original result to a repeated request, and refuses a different one.
    fn result_for(
        self,
        request: &Send,
        sender: &str,
        transaction: &Transaction<'_>,
    ) -> Result<Sent, Abort> {
        let opened = self.message.number == 1;
        let same_target = match &request.target {
            Target::Name(name) => opened && *name == self.recipient_name,
            Target::Conversation(conversation) => {
                !opened && *conversation == self.message.conversation
            }
        };
        if !same_target || self.sender != sender || self.body != request.body.as_str() {
            return Err(
                Failure::refused("this Message is already stored with other content.").into(),
            );
        }
        let opened_beside = if opened {
            let mut others = conversations::shared(transaction, sender, &self.recipient)?;
            others.retain(|other| other.0 < self.message.conversation.0);
            Some(others)
        } else {
            None
        };
        Ok(Sent {
            message: self.message,
            recipient: self.recipient_name,
            unread: self.unread,
            opened_beside,
        })
    }
}
