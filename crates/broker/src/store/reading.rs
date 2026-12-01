//! Reading Messages.
use super::{Abort, Store, agents, conversations};
use crate::{
    clock,
    failure::Failure,
    identity::Reader,
    reference::{ConversationRef, MessageRef},
    wire::read::{MarkRead, Message, Messages, PAGE, Read, What},
};
use rusqlite::{OptionalExtension, Params, Row, Transaction};

impl Store {
    pub(crate) fn messages(&self, request: &Read) -> Result<Messages, Failure> {
        match &request.reader {
            Reader::Session(session) => self.write(|transaction| {
                let reader = agents::registered(transaction, session, clock::now())?;
                find(transaction, &request.what, Some(&reader.agent))
            }),
            Reader::Operator => self.read(|transaction| find(transaction, &request.what, None)),
        }
    }

    pub(crate) fn mark_read(&self, request: &MarkRead) -> Result<(), Failure> {
        let MessageRef {
            conversation,
            number,
        } = request.through;
        self.write(|transaction| {
            let reader = agents::registered(transaction, &request.session, clock::now())?;
            let last = conversations::last(transaction, conversation)?;
            conversations::position(transaction, conversation, &reader.agent)?;
            if number > last {
                return Err(no_message(request.through).into());
            }
            transaction.execute(
                "UPDATE participants SET read_position = max(read_position, ?3)
                 WHERE conversation = ?1 AND agent_id = ?2",
                (conversation.0, &reader.agent, number),
            )?;
            Ok(())
        })?;
        tracing::info!(through = %request.through, "marked read");
        Ok(())
    }
}

/// Finds what an Agent, or else the Operator, asks for.
fn find(
    transaction: &Transaction<'_>,
    what: &What,
    reader: Option<&str>,
) -> Result<Messages, Abort> {
    let conversation = match what {
        What::Unread(conversation) => *conversation,
        What::From(first) | What::Message(first) => first.conversation,
        What::Stored(id) => with_id(transaction, id)?.reference.conversation,
    };
    let last = conversations::last(transaction, conversation)?;
    let position = match reader {
        Some(agent) => conversations::position(transaction, conversation, agent)?,
        None => 0,
    };
    match what {
        What::Unread(_) => {
            let agent =
                reader.ok_or_else(|| Failure::refused("the Operator has no Read Position."))?;
            page(
                transaction,
                conversations::unread(transaction, conversation, agent)?,
                "WHERE conversation = ?1 AND number > ?2 AND sender <> ?3 ORDER BY number",
                (conversation.0, position, agent),
            )
        }
        What::From(first) if first.number > last => Err(no_message(*first).into()),
        What::From(first) => page(
            transaction,
            last - first.number + 1,
            "WHERE conversation = ?1 AND number >= ?2 ORDER BY number",
            (conversation.0, first.number),
        ),
        What::Message(reference) => Ok(single(one(transaction, *reference)?)),
        What::Stored(id) => Ok(single(with_id(transaction, id)?)),
    }
}

fn single(message: Message) -> Messages {
    Messages {
        messages: vec![message],
        total: 1,
    }
}

const SELECT: &str = "SELECT conversation, number, name, sent_at, body FROM messages
     JOIN agents ON agents.id = sender ";

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        reference: MessageRef {
            conversation: ConversationRef(row.get(0)?),
            number: row.get(1)?,
        },
        sender: row.get(2)?,
        sent_at: row.get(3)?,
        body: row.get(4)?,
    })
}

/// Takes Messages until a page of them is full. Their Bodies are counted as they are stored;
/// printed, they are larger.
fn page(
    transaction: &Transaction<'_>,
    total: i64,
    which: &str,
    parameters: impl Params,
) -> Result<Messages, Abort> {
    let mut messages = Vec::new();
    let mut bytes = 0;
    let mut statement = transaction.prepare(&format!("{SELECT} {which}"))?;
    for found in statement.query_map(parameters, message)? {
        let found = found?;
        bytes += found.body.len();
        messages.push(found);
        if bytes >= PAGE {
            break;
        }
    }
    Ok(Messages {
        messages,
        total: usize::try_from(total).unwrap_or_default(),
    })
}

fn one(transaction: &Transaction<'_>, reference: MessageRef) -> Result<Message, Abort> {
    transaction
        .query_row(
            &format!("{SELECT} WHERE conversation = ?1 AND number = ?2"),
            (reference.conversation.0, reference.number),
            message,
        )
        .optional()?
        .ok_or_else(|| no_message(reference).into())
}

fn with_id(transaction: &Transaction<'_>, id: &str) -> Result<Message, Abort> {
    transaction
        .query_row(&format!("{SELECT} WHERE messages.id = ?1"), [id], message)
        .optional()?
        .ok_or_else(|| Failure::refused(format!("no Message {id} was stored.")).into())
}

fn no_message(reference: MessageRef) -> Failure {
    Failure::refused(format!("no Message {reference}."))
}
