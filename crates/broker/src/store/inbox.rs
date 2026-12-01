//! What an Agent has yet to see to.
use super::{Store, agents, calls};
use crate::{
    clock,
    failure::Failure,
    reference::ConversationRef,
    wire::inbox::{Inbox, Listed, UnreadConversation},
};
use rusqlite::Transaction;

/// How many characters of a Message a list shows.
const PREVIEW: usize = 60;

impl Store {
    pub(crate) fn inbox(&self, request: &Inbox) -> Result<Listed, Failure> {
        let now = clock::now();
        self.command(&request.session, now, |transaction| {
            let acting = agents::registered(transaction, &request.session, now)?;
            Ok(Listed {
                unread: unread(transaction, &acting.agent)?,
                owed: calls::owed(transaction, &acting.agent, None)?,
                awaited: calls::awaited(transaction, &acting.agent)?,
                name: acting.name,
            })
        })
    }
}

fn unread(transaction: &Transaction<'_>, agent: &str) -> rusqlite::Result<Vec<UnreadConversation>> {
    transaction
        // With min(), SQLite takes the other columns from the row that has the minimum.
        .prepare(
            "SELECT messages.conversation, name, count(*), body, min(number) FROM participants
             JOIN messages ON messages.conversation = participants.conversation
                 AND number > read_position AND sender <> participants.agent_id
             JOIN agents ON agents.id = sender
             WHERE participants.agent_id = ?1
             GROUP BY messages.conversation ORDER BY messages.conversation",
        )?
        .query_map([agent], |row| {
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
