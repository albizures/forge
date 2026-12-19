//! Messages as they are stored, whatever they are to a Call.
use super::{
    Abort, Attending,
    participants::{Acting, Recipient, parsed, unknown_value},
};
use crate::{
    body::Body,
    call::{Kind, Outcome},
    failure::Failure,
    listeners::Taking,
    reference::{ConversationRef, MessageRef},
    wire::send::Attention,
};
use rusqlite::{OptionalExtension, Row, Transaction};

/// The columns that [`kind`] reads.
pub(super) const KIND: &str = "kind, outcome,
     (SELECT request.number FROM messages AS request WHERE request.id = messages.answers)";

/// Reads a Message's kind from [`KIND`], whose first column is this one.
pub(super) fn kind(
    row: &Row<'_>,
    column: usize,
    conversation: ConversationRef,
) -> rusqlite::Result<Kind> {
    let kind: String = row.get(column)?;
    match kind.as_str() {
        "message" => Ok(Kind::Message),
        "request" => Ok(Kind::Request),
        "reply" => Ok(Kind::Reply {
            outcome: parsed(row, column + 1, Outcome::parse)?,
            to: MessageRef {
                conversation,
                number: row.get(column + 2)?,
            },
        }),
        _ => Err(unknown_value(column, &kind)),
    }
}

/// A Message to store.
pub(super) struct New<'a> {
    pub(super) id: &'a str,
    pub(super) message: MessageRef,
    pub(super) kind: Kind,
    pub(super) sender: &'a Acting,
    pub(super) recipient: &'a Recipient,
    pub(super) body: &'a Body,
    pub(super) sent_at: i64,
    /// What its sender has unread in the Conversation.
    pub(super) unread: i64,
}

impl New<'_> {
    /// Whether the Recipient is about to see it. This is for before the Message is committed, as
    /// that ends the waits for it, and the listening.
    pub(super) fn attention(&self, attending: &Attending<'_>) -> Attention {
        let Some(session) = &self.recipient.session else {
            return Attention::NoSession;
        };
        let recipient = &self.recipient.participant;
        if attending.waits.cover(recipient, self.message.conversation) {
            return Attention::Waiting;
        }
        match attending.listeners.taking(session) {
            Some(Taking::Listening) => Attention::Listening,
            Some(Taking::Since(last_checked)) => Attention::Busy { last_checked },
            None => Attention::NoNotices,
        }
    }

    pub(super) fn insert(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        let MessageRef {
            conversation,
            number,
        } = self.message;
        let (kind, answers, outcome) = match self.kind {
            Kind::Message => ("message", None, None),
            Kind::Request => ("request", None, None),
            Kind::Reply { to, outcome } => ("reply", Some(to.number), Some(outcome.as_str())),
        };
        transaction.execute(
            "INSERT INTO messages
                 (id, conversation, number, sender, session, body, sent_at, sender_unread,
                  kind, outcome, answers)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                 (SELECT id FROM messages WHERE conversation = ?2 AND number = ?11))",
            (
                self.id,
                conversation.0,
                number,
                &self.sender.participant,
                self.sender.session,
                self.body.as_str(),
                self.sent_at,
                self.unread,
                kind,
                outcome,
                answers,
            ),
        )?;
        transaction.execute(
            "INSERT INTO recipients (message, conversation, participant_id, had_session)
             VALUES (?1, ?2, ?3, ?4)",
            (
                self.id,
                conversation.0,
                &self.recipient.participant,
                self.recipient.session.is_some(),
            ),
        )?;
        Ok(())
    }
}

/// A Message that an earlier attempt stored.
pub(super) struct Stored {
    pub(super) message: MessageRef,
    sender: String,
    kind: Kind,
    body: String,
    pub(super) unread: i64,
    pub(super) recipient: String,
    pub(super) recipient_name: String,
    recipient_had_session: bool,
}

pub(super) fn stored(transaction: &Transaction<'_>, id: &str) -> rusqlite::Result<Option<Stored>> {
    transaction
        .query_row(
            &format!(
                "SELECT messages.conversation, number, sender, body, sender_unread, participants.id, name,
                     had_session, {KIND}
                 FROM messages
                 JOIN recipients ON recipients.message = messages.id
                 JOIN participants ON participants.id = recipients.participant_id
                 WHERE messages.id = ?1"
            ),
            [id],
            |row| {
                let conversation = ConversationRef(row.get(0)?);
                Ok(Stored {
                    message: MessageRef {
                        conversation,
                        number: row.get(1)?,
                    },
                    sender: row.get(2)?,
                    body: row.get(3)?,
                    unread: row.get(4)?,
                    recipient: row.get(5)?,
                    recipient_name: row.get(6)?,
                    recipient_had_session: row.get(7)?,
                    kind: kind(row, 8, conversation)?,
                })
            },
        )
        .optional()
}

impl Stored {
    /// What its sender is told again of the Recipient.
    pub(super) fn attention(&self) -> Attention {
        if self.recipient_had_session {
            Attention::Unknown
        } else {
            Attention::NoSession
        }
    }

    /// Refuses a repeated UUID that does not come with what was stored under it.
    pub(super) fn check(
        &self,
        sender: &Acting,
        kind: Kind,
        body: &Body,
        same_target: bool,
    ) -> Result<(), Failure> {
        if same_target
            && self.sender == sender.participant
            && self.kind == kind
            && self.body == body.as_str()
        {
            Ok(())
        } else {
            Err(Failure::refused(
                "this Message is already stored with other content.",
            ))
        }
    }
}

pub(super) fn no_message(reference: MessageRef) -> Failure {
    Failure::refused(format!("no Message {reference}."))
}

/// A Message, to whoever answers it.
pub(super) struct Found {
    pub(super) id: String,
    pub(super) sender: String,
    pub(super) kind: Kind,
}

pub(super) fn find(transaction: &Transaction<'_>, reference: MessageRef) -> Result<Found, Abort> {
    transaction
        .query_row(
            &format!(
                "SELECT id, sender, {KIND} FROM messages WHERE conversation = ?1 AND number = ?2"
            ),
            (reference.conversation.0, reference.number),
            |row| {
                Ok(Found {
                    id: row.get(0)?,
                    sender: row.get(1)?,
                    kind: kind(row, 2, reference.conversation)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| no_message(reference).into())
}
