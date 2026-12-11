//! Calls that no Reply has settled. Those whose Recipient is Retired never will be; those whose
//! sender is Retired cannot be, and are owed no more.
use super::inbox::preview;
use crate::{
    reference::{ConversationRef, MessageRef},
    wire::inbox::OpenCall,
};
use rusqlite::Transaction;

/// Whether the Request in `messages` has no Reply from the Recipient in `recipients`.
pub(super) const UNANSWERED: &str = "NOT EXISTS (SELECT 1 FROM messages AS reply
     WHERE reply.answers = messages.id AND reply.sender = recipients.participant_id)";

/// The Requests a Participant has yet to answer, in one Conversation or in all.
pub(super) fn owed(
    transaction: &Transaction<'_>,
    participant: &str,
    conversation: Option<ConversationRef>,
) -> rusqlite::Result<Vec<OpenCall>> {
    let mut calls = open(
        transaction,
        participant,
        conversation,
        "recipients.participant_id",
        "messages.sender",
    )?;
    calls.retain(|call| !call.other_retired);
    Ok(calls)
}

/// A Participant's own Requests that have yet to be answered.
pub(super) fn awaited(
    transaction: &Transaction<'_>,
    participant: &str,
) -> rusqlite::Result<Vec<OpenCall>> {
    open(
        transaction,
        participant,
        None,
        "messages.sender",
        "recipients.participant_id",
    )
}

/// Lists open Calls in which a Participant has one role, and another Participant the other.
fn open(
    transaction: &Transaction<'_>,
    participant: &str,
    conversation: Option<ConversationRef>,
    role: &str,
    other: &str,
) -> rusqlite::Result<Vec<OpenCall>> {
    transaction
        .prepare(&format!(
            "SELECT messages.conversation, number, name, sent_at, body, number > read_position,
                 retired_at IS NOT NULL
             FROM conversation_participants
             JOIN messages ON messages.conversation = conversation_participants.conversation
                 AND kind = 'request'
             JOIN recipients ON recipients.message = messages.id
             JOIN participants ON participants.id = {other}
             WHERE conversation_participants.participant_id = ?1 AND {role} = ?1
                 AND (?2 IS NULL OR messages.conversation = ?2)
                 AND {UNANSWERED}
             ORDER BY messages.conversation, number"
        ))?
        .query_map((participant, conversation.map(|found| found.0)), |row| {
            let body: String = row.get(4)?;
            Ok(OpenCall {
                request: MessageRef {
                    conversation: ConversationRef(row.get(0)?),
                    number: row.get(1)?,
                },
                other: row.get(2)?,
                sent_at: row.get(3)?,
                preview: preview(&body),
                unread: row.get(5)?,
                other_retired: row.get(6)?,
            })
        })?
        .collect()
}
