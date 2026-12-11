//! What a Participant has yet to see to.
use super::{Store, calls, conversations::UNREAD, participants};
use crate::{
    clock,
    failure::Failure,
    identity::Session,
    reference::ConversationRef,
    wire::inbox::{Listed, UnreadConversation},
};
use rusqlite::Transaction;

/// How many characters of a Message a list shows.
const PREVIEW: usize = 60;

impl Store {
    pub(crate) fn inbox(&self, session: &Session) -> Result<Listed, Failure> {
        let now = clock::now()?;
        self.command(session, now, |transaction| {
            let acting = participants::registered(transaction, session, now)?;
            Ok(Listed {
                unread: unread(transaction, &acting.participant)?,
                owed: calls::owed(transaction, &acting.participant, None)?,
                awaited: calls::awaited(transaction, &acting.participant)?,
                name: acting.name,
            })
        })
    }
}

fn unread(
    transaction: &Transaction<'_>,
    participant: &str,
) -> rusqlite::Result<Vec<UnreadConversation>> {
    transaction
        // With min(), SQLite takes the other columns from the row that has the minimum.
        .prepare(&format!(
            "SELECT messages.conversation, name, count(*), body, min(number) FROM {UNREAD}
             JOIN participants ON participants.id = sender
             WHERE conversation_participants.participant_id = ?1
             GROUP BY messages.conversation ORDER BY messages.conversation"
        ))?
        .query_map([participant], |row| {
            let body: String = row.get(3)?;
            Ok(UnreadConversation {
                conversation: ConversationRef(row.get(0)?),
                sender: row.get(1)?,
                count: row.get(2)?,
                preview: preview(&body),
            })
        })?
        .collect()
}

/// The first line of a Body that is not blank, cut if it is long.
pub(super) fn preview(body: &str) -> String {
    let line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if line.chars().count() <= PREVIEW {
        return line.to_owned();
    }
    line.chars().take(PREVIEW - 1).chain(['…']).collect()
}
