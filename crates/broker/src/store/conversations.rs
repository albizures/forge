//! Conversations and who takes part in them.
use super::{
    Abort,
    agents::{self, Recipient},
    spawns,
};
use crate::{failure::Failure, reference::ConversationRef};
use rusqlite::{OptionalExtension, Transaction};

/// The Conversations two Agents share, oldest first.
pub(super) fn shared(
    transaction: &Transaction<'_>,
    one: &str,
    other: &str,
) -> rusqlite::Result<Vec<ConversationRef>> {
    transaction
        .prepare(
            "SELECT conversation FROM participants WHERE agent_id = ?1
             INTERSECT SELECT conversation FROM participants WHERE agent_id = ?2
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
            "INSERT INTO participants (conversation, agent_id) VALUES (?1, ?2)",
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

/// Refuses a Conversation with a Child that is hidden, which goes if its Spawn fails.
pub(super) fn check_shown(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
) -> Result<(), Abort> {
    let hidden: Option<String> = transaction
        .query_row(
            &format!(
                "SELECT name FROM participants JOIN agents ON agents.id = agent_id
                 WHERE conversation = ?1 AND {}",
                spawns::hidden("agent_id")
            ),
            [conversation.0],
            |row| row.get(0),
        )
        .optional()?;
    match hidden {
        Some(name) => Err(agents::being_spawned(&name).into()),
        None => Ok(()),
    }
}

/// Finds a Participant's Read Position, and refuses anyone else.
pub(super) fn position(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    agent: &str,
) -> Result<i64, Abort> {
    let position = transaction
        .query_row(
            "SELECT read_position FROM participants WHERE conversation = ?1 AND agent_id = ?2",
            (conversation.0, agent),
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            Abort::from(Failure::refused(format!(
                "you are not a Participant of {conversation}."
            )))
        })?;
    check_shown(transaction, conversation)?;
    Ok(position)
}

/// Joins Participants to the Messages they have unread.
pub(super) const UNREAD: &str = "participants
     JOIN messages ON messages.conversation = participants.conversation
         AND number > read_position AND sender <> participants.agent_id";

/// Counts what a Participant has unread.
pub(super) fn unread(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    agent: &str,
) -> rusqlite::Result<i64> {
    transaction.query_row(
        &format!(
            "SELECT count(*) FROM {UNREAD}
             WHERE participants.conversation = ?1 AND participants.agent_id = ?2"
        ),
        (conversation.0, agent),
        |row| row.get(0),
    )
}

/// Finds the other Participant, and refuses one that is Retired.
pub(super) fn recipient(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    agent: &str,
) -> Result<Recipient, Abort> {
    let id: String = transaction.query_row(
        "SELECT agent_id FROM participants WHERE conversation = ?1 AND agent_id <> ?2",
        (conversation.0, agent),
        |row| row.get(0),
    )?;
    agents::recipient(transaction, id)
}
