//! What is stored of Spawns.
use super::agents::parsed;
use crate::{
    identity::Vendor,
    reference::{ConversationRef, MessageRef},
    wire::{
        agents::{ParentRow, SpawnRow},
        spawn::{Place, SpawnResult},
    },
};
use rusqlite::{OptionalExtension, Row, Transaction, types::Type};

/// Whether the Agent whose ID is in this column is a Child that is hidden.
pub(super) fn hidden(agent: &str) -> String {
    format!("EXISTS (SELECT 1 FROM spawns WHERE child = {agent} AND shown_at IS NULL)")
}

/// Whether an Agent is a Child that is hidden.
pub(super) fn is_hidden(transaction: &Transaction<'_>, agent: &str) -> rusqlite::Result<bool> {
    transaction.query_row(&format!("SELECT {}", hidden("?1")), [agent], |row| {
        row.get(0)
    })
}

/// Records that a Session was seen. If it is the one chosen for a Child, the Spawn is started.
pub(super) fn seen(transaction: &Transaction<'_>, session: i64, at: i64) -> rusqlite::Result<()> {
    transaction.execute(
        "UPDATE spawns SET result = 'started', result_at = ?2, shown_at = coalesce(shown_at, ?2)
         WHERE session = ?1 AND result IS NOT 'started'",
        (session, at),
    )?;
    Ok(())
}

/// Finds the Spawn of a Child.
pub(super) fn of(transaction: &Transaction<'_>, child: &str) -> rusqlite::Result<Option<SpawnRow>> {
    transaction
        .query_row(
            "SELECT began_at, result_at, result, spawns.vendor, spawns.directory, arguments,
                 account, spawns.herdr_socket, workspace, tab, spawns.pane, agents.name,
                 sessions.session_id, messages.conversation, messages.number
             FROM spawns
             LEFT JOIN agents ON agents.id = parent
             LEFT JOIN sessions ON sessions.id = parent_session
             LEFT JOIN messages ON messages.id = message
             WHERE child = ?1",
            [child],
            |row| {
                let result_at: Option<i64> = row.get(1)?;
                let parent: Option<String> = row.get(11)?;
                Ok(SpawnRow {
                    began: row.get(0)?,
                    result: result_at
                        .map(|at| {
                            Ok::<_, rusqlite::Error>((parsed(row, 2, SpawnResult::parse)?, at))
                        })
                        .transpose()?,
                    vendor: parsed(row, 3, Vendor::parse)?,
                    directory: row.get(4)?,
                    arguments: arguments(row, 5)?,
                    account: row.get(6)?,
                    herdr: row.get(7)?,
                    workspace: row.get(8)?,
                    place: place(row, 9)?,
                    parent: parent
                        .map(|name| {
                            Ok::<_, rusqlite::Error>(ParentRow {
                                name,
                                session: row.get(12)?,
                            })
                        })
                        .transpose()?,
                    message: message(row, 13)?,
                })
            },
        )
        .optional()
}

/// Reads a tab and a pane, if there are, from this column and the next.
pub(super) fn place(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Place>> {
    let tab: Option<String> = row.get(column)?;
    let pane: Option<String> = row.get(column + 1)?;
    Ok(tab.zip(pane).map(|(tab, pane)| Place { tab, pane }))
}

/// Reads a Conversation and a number in it, if there are, from this column and the next.
pub(super) fn message(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<MessageRef>> {
    let conversation: Option<i64> = row.get(column)?;
    let number: Option<i64> = row.get(column + 1)?;
    Ok(conversation
        .zip(number)
        .map(|(conversation, number)| MessageRef {
            conversation: ConversationRef(conversation),
            number,
        }))
}

fn arguments(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<String>> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}
