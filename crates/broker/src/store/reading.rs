//! Reading Messages.
use super::{
    Abort, Store, agents, calls, conversations,
    messages::{self, KIND, no_message},
};
use crate::{
    clock,
    failure::Failure,
    identity::Reader,
    reference::{ConversationRef, MessageRef},
    wire::read::{MarkRead, Message, PAGE, Page, Read, What},
};
use rusqlite::{OptionalExtension, Params, Row, Transaction};

impl Store {
    pub(crate) fn messages(&self, request: &Read) -> Result<Page, Failure> {
        let now = clock::now()?;
        match &request.reader {
            Reader::Session(session) => self.command(session, now, |transaction| {
                let reader = agents::registered(transaction, session, now)?;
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
        let now = clock::now()?;
        self.command(&request.session, now, |transaction| {
            let reader = agents::registered(transaction, &request.session, now)?;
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
fn find(transaction: &Transaction<'_>, what: &What, reader: Option<&str>) -> Result<Page, Abort> {
    let conversation = match what {
        What::Unread(conversation) => *conversation,
        What::From(first) | What::Message(first) => first.conversation,
        What::Stored(id) => with_id(transaction, id)?.reference.conversation,
    };
    let last = conversations::last(transaction, conversation)?;
    let position = if let Some(agent) = reader {
        conversations::position(transaction, conversation, agent)?
    } else {
        conversations::check_shown(transaction, conversation)?;
        0
    };
    let mut found = match what {
        What::Unread(_) => {
            let agent =
                reader.ok_or_else(|| Failure::refused("the Operator has no Read Position."))?;
            page(
                transaction,
                conversations::unread(transaction, conversation, agent)?,
                "WHERE conversation = ?1 AND number > ?2 AND sender <> ?3 ORDER BY number",
                (conversation.0, position, agent),
            )?
        }
        What::From(first) if first.number > last => return Err(no_message(*first).into()),
        What::From(first) => page(
            transaction,
            last - first.number + 1,
            "WHERE conversation = ?1 AND number >= ?2 ORDER BY number",
            (conversation.0, first.number),
        )?,
        What::Message(reference) => return Ok(single(one(transaction, *reference)?)),
        What::Stored(id) => return Ok(single(with_id(transaction, id)?)),
    };
    if let Some(agent) = reader {
        let owed = calls::owed(transaction, agent, Some(conversation))?;
        found.owed = owed.into_iter().map(|call| call.request).collect();
    }
    Ok(found)
}

fn single(message: Message) -> Page {
    Page {
        messages: vec![message],
        total: 1,
        owed: Vec::new(),
    }
}

/// Selects Messages as [`message`] reads them.
fn select(which: &str) -> String {
    format!(
        "SELECT conversation, number, name, sent_at, body, {KIND} FROM messages
         JOIN agents ON agents.id = sender {which}"
    )
}

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    let conversation = ConversationRef(row.get(0)?);
    Ok(Message {
        reference: MessageRef {
            conversation,
            number: row.get(1)?,
        },
        sender: row.get(2)?,
        sent_at: row.get(3)?,
        body: row.get(4)?,
        kind: messages::kind(row, 5, conversation)?,
    })
}

/// Takes Messages until a page of them is full. Their Bodies are counted as they are stored;
/// printed, they are larger.
fn page(
    transaction: &Transaction<'_>,
    total: i64,
    which: &str,
    parameters: impl Params,
) -> Result<Page, Abort> {
    let mut messages = Vec::new();
    let mut bytes = 0;
    let mut statement = transaction.prepare(&select(which))?;
    for found in statement.query_map(parameters, message)? {
        let found = found?;
        bytes += found.body.len();
        messages.push(found);
        if bytes >= PAGE {
            break;
        }
    }
    Ok(Page {
        messages,
        total: usize::try_from(total).unwrap_or_default(),
        owed: Vec::new(),
    })
}

fn one(transaction: &Transaction<'_>, reference: MessageRef) -> Result<Message, Abort> {
    transaction
        .query_row(
            &select("WHERE conversation = ?1 AND number = ?2"),
            (reference.conversation.0, reference.number),
            message,
        )
        .optional()?
        .ok_or_else(|| no_message(reference).into())
}

fn with_id(transaction: &Transaction<'_>, id: &str) -> Result<Message, Abort> {
    transaction
        .query_row(&select("WHERE messages.id = ?1"), [id], message)
        .optional()?
        .ok_or_else(|| Failure::refused(format!("no Message {id} was stored.")).into())
}
