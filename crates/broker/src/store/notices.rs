//! Notices: which Messages a Session is yet to be told of. None of this counts as its Participant
//! being seen, as no agent asks for it.
use super::{
    Abort, Store,
    conversations::{self, UNREAD},
    messages::{KIND, no_message},
    participants, waiting,
};
use crate::{
    failure::Failure,
    identity::Session,
    listeners::Caller,
    reference::ConversationRef,
    wire::{
        notices::{Due, MarkNoticed},
        wait::Unread,
    },
};
use rusqlite::Transaction;

impl Store {
    /// Finds what is due to the Session that is told, as the Participant of the one that acts.
    pub(crate) fn notices(&self, Caller { acting, told }: &Caller) -> Result<Due, Failure> {
        self.read(|transaction| {
            let participant = participants::registered_unseen(transaction, acting)?;
            Ok(Due {
                messages: due(transaction, &participant, told)?,
                participant,
            })
        })
    }

    pub(crate) fn mark_noticed(
        &self,
        request: &MarkNoticed,
        Caller { acting, told }: &Caller,
    ) -> Result<(), Failure> {
        let participant = &request.participant;
        self.write(|transaction| {
            participants::still_acting(transaction, acting, participant)?;
            for through in &request.through {
                let conversation = through.conversation;
                let last = conversations::last(transaction, conversation)?;
                let read = conversations::position(transaction, conversation, participant)?;
                if through.number > last {
                    return Err(no_message(*through).into());
                }
                // Read since it was told, so that no position is needed.
                if through.number <= read {
                    continue;
                }
                transaction.execute(
                    "INSERT INTO notice_positions
                         (participant_id, conversation, vendor, session_id, position)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT DO UPDATE SET position = max(position, excluded.position)",
                    (
                        participant,
                        conversation.0,
                        told.vendor.as_str(),
                        told.id.as_str(),
                        through.number,
                    ),
                )?;
            }
            Ok(())
        })
    }
}

/// What others sent a Participant that is past both its Read Position and this Session's Notice
/// Position.
fn due(
    transaction: &Transaction<'_>,
    participant: &str,
    told: &Session,
) -> rusqlite::Result<Vec<Unread>> {
    transaction
        .prepare(&format!(
            "SELECT messages.conversation, number, name, {KIND} FROM {UNREAD}
             JOIN participants ON participants.id = sender
             LEFT JOIN notice_positions
                 ON notice_positions.participant_id = conversation_participants.participant_id
                 AND notice_positions.conversation = messages.conversation
                 AND notice_positions.vendor = ?2 AND notice_positions.session_id = ?3
             WHERE conversation_participants.participant_id = ?1 AND number > coalesce(position, 0)
             ORDER BY messages.conversation, number"
        ))?
        .query_map(
            (participant, told.vendor.as_str(), told.id.as_str()),
            waiting::unread_row,
        )?
        .collect()
}

/// Removes the Notice Positions that a Participant's Read Position has reached.
pub(super) fn forget_read(
    transaction: &Transaction<'_>,
    conversation: ConversationRef,
    participant: &str,
) -> Result<(), Abort> {
    let read = conversations::position(transaction, conversation, participant)?;
    transaction.execute(
        "DELETE FROM notice_positions
         WHERE participant_id = ?1 AND conversation = ?2 AND position <= ?3",
        (participant, conversation.0, read),
    )?;
    Ok(())
}

/// Removes every Notice Position of a Participant that is Retired.
pub(super) fn forget(transaction: &Transaction<'_>, participant: &str) -> rusqlite::Result<()> {
    transaction.execute(
        "DELETE FROM notice_positions WHERE participant_id = ?1",
        [participant],
    )?;
    Ok(())
}
