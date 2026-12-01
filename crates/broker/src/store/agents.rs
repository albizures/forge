//! Looking Agents up.
use super::{Abort, Store};
use crate::{
    failure::{Failure, Word},
    identity::{Session, Vendor},
    wire::agents::AgentRow,
};
use rusqlite::{OptionalExtension, Row, Transaction, types::Type};

/// The Agent a caller acts as.
pub(super) struct Acting {
    /// The Agent's UUID.
    pub(super) agent: String,
    /// The row of this period in which its Session acts as it.
    pub(super) session: i64,
    pub(super) name: String,
}

/// Finds the Agent a Session acts as, and records that it was seen. A command that names its
/// Session starts here.
pub(super) fn acting(
    transaction: &Transaction<'_>,
    session: &Session,
    now: i64,
) -> rusqlite::Result<Option<Acting>> {
    let found = transaction
        .query_row(
            "UPDATE sessions SET last_seen_at = max(last_seen_at, ?3)
             WHERE vendor = ?1 AND session_id = ?2 AND ended_at IS NULL
             RETURNING agent_id, id, (SELECT name FROM agents WHERE agents.id = agent_id)",
            (session.vendor.as_str(), session.id.as_str(), now),
            |row| {
                Ok(Acting {
                    agent: row.get(0)?,
                    session: row.get(1)?,
                    name: row.get(2)?,
                })
            },
        )
        .optional()?;
    Ok(found)
}

/// Like [`acting`], for commands that only an Agent may give.
pub(super) fn registered(
    transaction: &Transaction<'_>,
    session: &Session,
    now: i64,
) -> Result<Acting, Abort> {
    acting(transaction, session, now)?.ok_or_else(|| {
        Failure::new(Word::NotRegistered, "this Session has no Name.")
            .next("broker register --name <name>")
            .into()
    })
}

/// The Agent that holds a Name.
pub(super) fn holder(transaction: &Transaction<'_>, name: &str) -> Result<String, Abort> {
    transaction
        .query_row(
            "SELECT id FROM agents WHERE name = ?1 AND retired_at IS NULL",
            [name],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| nobody(name).into())
}

impl Store {
    /// Lists Agents, those seen last first, or the one with this Name.
    pub(crate) fn agents(
        &self,
        name: Option<&str>,
        retired: bool,
    ) -> Result<Vec<AgentRow>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare(
                "SELECT name, vendor, directory, last_seen_at FROM agents
                 JOIN sessions ON sessions.id =
                     (SELECT id FROM sessions AS latest WHERE latest.agent_id = agents.id
                      ORDER BY ended_at IS NULL DESC, id DESC LIMIT 1)
                 WHERE (?2 OR retired_at IS NULL) AND (?1 IS NULL OR name = ?1)
                 ORDER BY last_seen_at DESC, name",
            )?;
            let rows = statement
                .query_map((name, retired), agent_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            match name {
                Some(name) if rows.is_empty() => Err(Abort::Failure(nobody(name))),
                _ => Ok(rows),
            }
        })
    }
}

/// Reads an Agent's Name, and its current or latest Session's vendor, directory and last sighting.
fn agent_row(row: &Row<'_>) -> rusqlite::Result<AgentRow> {
    Ok(AgentRow {
        name: row.get(0)?,
        vendor: vendor(row, 1)?,
        directory: row.get(2)?,
        last_seen: row.get(3)?,
    })
}

fn vendor(row: &Row<'_>, column: usize) -> rusqlite::Result<Vendor> {
    let text: String = row.get(column)?;
    Vendor::parse(&text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            Type::Text,
            format!("unknown vendor {text}").into(),
        )
    })
}

fn nobody(name: &str) -> Failure {
    Failure::refused(format!(
        "nobody is called {}. broker agents lists Names.",
        crate::paths::printable(name)
    ))
}
