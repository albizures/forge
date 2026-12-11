//! Conversations and who takes part in them.
use super::{
    Abort,
    participants::{self, Recipient},
};
use crate::{failure::Failure, reference::ConversationRef};
use rusqlite::{OptionalExtension, Transaction};

/// The Conversations two Participants share, oldest first.
pub(super) fn shared(
    transaction: &Transaction<'_>,
    one: &str,
    other: &str,
) -> rusqlite::Result<Vec<ConversationRef>> {
    transaction
        .prepare(
            "SELECT conversation FROM conversation_participants WHERE participant_id = ?1
             INTERSECT SELECT conversation FROM conversation_participants WHERE participant_id = ?2
             ORDER BY conversation",
        )?
        .query_map((one, other), |row| row.get(0).map(ConversationRef))?
        .collect()
}

pub(super) fn open(
    transaction: &Transaction<'_>,
    participants: [&str; 2],
) -> Result<ConversationRef, Abort> {
    transaction.execute("INSERT INTO conversations DEFAULT VALUES", [])?;
    let conversation = ConversationRef(transaction.last_insert_rowid());
    for participant in participants {
        transaction.execute(
            "INSERT INTO conversation_participants (conversation, participant_id) VALUES (?1, ?2)",
            (conversation.0, participant),
        )?;
    }
    Ok(conversation)
}

/// Finds the number of a Conversation's last Message.
pub(super) fn last(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
) -> Result<i64, Abort> {
    let exists: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM conversations WHERE number = ?1)",
        [conversation.0],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(Failure::refused(format!("no Conversation {conversation}.")).into());
    }
    Ok(transaction.query_row(
        "SELECT coalesce(max(number), 0) FROM messages WHERE conversation = ?1",
        [conversation.0],
        |row| row.get(0),
    )?)
}

/// Finds a Participant's Read Position, and refuses anyone else.
pub(super) fn position(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    participant: &str,
) -> Result<i64, Abort> {
    transaction
        .query_row(
            "SELECT read_position FROM conversation_participants WHERE conversation = ?1 AND participant_id = ?2",
            (conversation.0, participant),
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            Abort::from(Failure::refused(format!(
                "you are not a Participant of {conversation}."
            )))
        })
}

/// Joins Conversations' Participants to the Messages they have unread.
pub(super) const UNREAD: &str = "conversation_participants
     JOIN messages ON messages.conversation = conversation_participants.conversation
         AND number > read_position AND sender <> conversation_participants.participant_id";

/// Counts what a Participant has unread.
pub(super) fn unread(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    participant: &str,
) -> rusqlite::Result<i64> {
    transaction.query_row(
        &format!(
            "SELECT count(*) FROM {UNREAD}
             WHERE conversation_participants.conversation = ?1 AND conversation_participants.participant_id = ?2"
        ),
        (conversation.0, participant),
        |row| row.get(0),
    )
}

/// Finds the other Participant, and refuses one that is Retired.
pub(super) fn recipient(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    participant: &str,
) -> Result<Recipient, Abort> {
    let id: String = transaction.query_row(
        "SELECT participant_id FROM conversation_participants WHERE conversation = ?1 AND participant_id <> ?2",
        (conversation.0, participant),
        |row| row.get(0),
    )?;
    participants::recipient(transaction, id)
}
