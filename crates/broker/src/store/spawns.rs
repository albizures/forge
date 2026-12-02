//! What is stored of Spawns.
use super::{
    agents::{parsed, unknown_value},
    registration,
};
use crate::{
    failure::{Failure, Word},
    identity::Vendor,
    paths::printable,
    reference::{ConversationRef, MessageRef},
    wire::{
        agents::{ParentRow, SpawnRow},
        spawn::{Place, SpawnResult, Why},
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

/// Hides a Child no more. Should it replace an Agent, that is Retired now.
pub(super) fn show(transaction: &Transaction<'_>, spawn: &str, now: i64) -> rusqlite::Result<()> {
    let shown: Option<(String, Option<String>)> = transaction
        .query_row(
            "UPDATE spawns SET shown_at = ?2 WHERE id = ?1 AND shown_at IS NULL
             RETURNING child, replaces",
            (spawn, now),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((child, Some(old))) = shown {
        registration::retire(transaction, &old, now)?;
        transaction.execute("UPDATE agents SET reserved = 0 WHERE id = ?1", [child])?;
    }
    Ok(())
}

/// Records that a Session was seen. If it is the one chosen for a Child, the Spawn is started.
pub(super) fn seen(transaction: &Transaction<'_>, session: i64, at: i64) -> rusqlite::Result<()> {
    let spawn: Option<String> = transaction
        .query_row(
            "SELECT id FROM spawns WHERE session = ?1 AND result IS NOT 'started'",
            [session],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(spawn) = spawn {
        show(transaction, &spawn, at)?;
        transaction.execute(
            "UPDATE spawns SET result = 'started', result_at = ?2 WHERE id = ?1",
            (spawn, at),
        )?;
    }
    Ok(())
}

/// Finds the Spawn of a Child.
pub(super) fn of(transaction: &Transaction<'_>, child: &str) -> rusqlite::Result<Option<SpawnRow>> {
    transaction
        .query_row(
            "SELECT began_at, result_at, result, spawns.vendor, spawns.directory, arguments,
                 account, spawns.herdr_socket, workspace, tab, spawns.pane, agents.name,
                 sessions.session_id, messages.conversation, messages.number, why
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
                        .map(|at| Ok::<_, rusqlite::Error>((self::result(row, 2, 15)?, at)))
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

/// Reads a result from this column, and why it is uncertain, if it is, from the other.
pub(super) fn result(row: &Row<'_>, column: usize, why: usize) -> rusqlite::Result<SpawnResult> {
    let result: String = row.get(column)?;
    match result.as_str() {
        "started" => Ok(SpawnResult::Started),
        "uncertain" => Ok(SpawnResult::Uncertain(parsed(row, why, Why::parse)?)),
        _ => Err(unknown_value(column, &result)),
    }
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

/// A Spawn that started nothing, as whoever asked for it is told.
pub(crate) struct Failed {
    pub(crate) name: String,
    /// Whether it was to replace the Agent that holds the Name.
    pub(crate) replaces: bool,
    pub(crate) because: String,
    /// The tab, if one was opened, and what became of it.
    pub(crate) tab: Option<(Place, TabIs)>,
    pub(crate) herdr: String,
}

/// What became of a tab that nothing was started in.
#[derive(Clone, Copy)]
pub(crate) enum TabIs {
    Closed,
    Open,
    /// herdr was asked to close it, and its answer does not say whether it did.
    Unknown,
}

impl TabIs {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
            Self::Unknown => "unknown",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Closed, Self::Open, Self::Unknown]
            .into_iter()
            .find(|is| is.as_str() == text)
    }
}

impl Failed {
    pub(crate) fn failure(&self) -> Failure {
        let name = &self.name;
        let holder = if self.replaces {
            format!("the Agent called {name} stays")
        } else {
            "its Name is free".to_owned()
        };
        let tab = match &self.tab {
            None => String::new(),
            Some((_, TabIs::Closed)) => " Its tab was closed.".to_owned(),
            Some((place, TabIs::Open)) => {
                format!(" Tab {} was not closed.", printable(&place.tab))
            }
            Some((place, TabIs::Unknown)) => format!(
                " It is not known whether tab {} was closed.",
                printable(&place.tab)
            ),
        };
        let failure = Failure::new(
            Word::Failed,
            format!(
                "{name} was not started: {}. Nothing of it is kept, and {holder}.{tab}",
                self.because
            ),
        );
        match &self.tab {
            Some((place, TabIs::Open | TabIs::Unknown)) => failure.next(format!(
                "look at pane {} of {} before spawning again.",
                printable(&place.pane),
                printable(&self.herdr)
            )),
            Some((_, TabIs::Closed)) | None => failure,
        }
    }
}

/// Finds a Spawn that failed.
pub(super) fn failed(
    transaction: &Transaction<'_>,
    spawn: &str,
) -> rusqlite::Result<Option<Failed>> {
    transaction
        .query_row(
            "SELECT name, replaces, because, herdr_socket, tab, pane, tab_is
             FROM failed_spawns WHERE id = ?1",
            [spawn],
            |row| {
                let tab = match place(row, 4)? {
                    Some(place) => Some((place, parsed(row, 6, TabIs::parse)?)),
                    None => None,
                };
                Ok(Failed {
                    name: row.get(0)?,
                    replaces: row.get(1)?,
                    because: row.get(2)?,
                    herdr: row.get(3)?,
                    tab,
                })
            },
        )
        .optional()
}

fn arguments(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<String>> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}
