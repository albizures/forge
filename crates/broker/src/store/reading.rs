//! Reading Messages.
use super::{
    Abort, Store, calls, conversations,
    messages::{self, KIND, no_message},
    notices, participants,
};
use crate::{
    clock,
    failure::Failure,
    identity::{Reader, Session},
    reference::{ConversationRef, MessageRef},
    wire::read::{MarkRead, Message, PAGE, Page, What},
};
use rusqlite::{OptionalExtension, Params, Row, Transaction};

impl Store {
    pub(crate) fn messages(&self, what: &What, reader: &Reader) -> Result<Page, Failure> {
        let now = clock::now()?;
        match reader {
            Reader::Session(session) => self.command(session, now, |transaction| {
                let reader = participants::registered(transaction, session, now)?;
                find(transaction, what, Some(&reader.participant))
            }),
            Reader::Operator => self.read(|transaction| find(transaction, what, None)),
        }
    }

    pub(crate) fn mark_read(&self, request: &MarkRead, session: &Session) -> Result<(), Failure> {
        let MessageRef {
            conversation,
            number,
        } = request.through;
        let now = clock::now()?;
        self.command(session, now, |transaction| {
            let reader = participants::registered(transaction, session, now)?;
            let last = conversations::last(transaction, conversation)?;
            conversations::position(transaction, conversation, &reader.participant)?;
            if number > last {
                return Err(no_message(request.through).into());
            }
            transaction.execute(
                "UPDATE conversation_participants SET read_position = max(read_position, ?3)
                 WHERE conversation = ?1 AND participant_id = ?2",
                (conversation.0, &reader.participant, number),
            )?;
            notices::forget_read(transaction, conversation, &reader.participant)?;
            Ok(())
        })?;
        tracing::info!(through = %request.through, "marked read");
        Ok(())
    }
}

/// Finds what a Participant, or else the Operator, asks for.
fn find(transaction: &Transaction<'_>, what: &What, reader: Option<&str>) -> Result<Page, Abort> {
    let conversation = match what {
        What::Unread(conversation) => *conversation,
        What::From(first) | What::Message(first) => first.conversation,
        What::Stored(id) => with_id(transaction, id)?.reference.conversation,
    };
    let last = conversations::last(transaction, conversation)?;
    let position = if let Some(participant) = reader {
        conversations::position(transaction, conversation, participant)?
    } else {
        0
    };
    let mut found = match what {
        What::Unread(_) => {
            let participant =
                reader.ok_or_else(|| Failure::refused("the Operator has no Read Position."))?;
            page(
                transaction,
                conversations::unread(transaction, conversation, participant)?,
                "WHERE conversation = ?1 AND number > ?2 AND sender <> ?3 ORDER BY number",
                (conversation.0, position, participant),
            )?
        }
        What::From(first) if first.number > last => return Err(no_message(*first).into()),
        What::From(first) => page(
            transaction,
            last - first.number + 1,
            "WHERE conversation = ?1 AND number >= ?2 ORDER BY number",
            (conversation.0, first.number),
        )?,
        What::Message(reference) => single(one(transaction, *reference)?),
        What::Stored(id) => single(with_id(transaction, id)?),
    };
    if let Some(participant) = reader {
        if let What::Unread(_) | What::From(_) = what {
            let owed = calls::owed(transaction, participant, Some(conversation))?;
            found.owed = owed.into_iter().map(|call| call.request).collect();
        }
        let unread = conversations::unread(transaction, conversation, participant)?;
        found.unread = usize::try_from(unread).unwrap_or_default();
    }
    Ok(found)
}

fn single(message: Message) -> Page {
    Page {
        messages: vec![message],
        total: 1,
        owed: Vec::new(),
        unread: 0,
    }
}

/// Selects Messages as [`message`] reads them.
fn select(which: &str) -> String {
    format!(
        "SELECT conversation, number, name, sent_at, body, {KIND} FROM messages
         JOIN participants ON participants.id = sender {which}"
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
        unread: 0,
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
