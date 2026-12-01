//! What herdr showed of current Sessions. Only the latest is kept.
use super::{Store, agents::parsed, calls::UNANSWERED, spawns};
use crate::{
    failure::Failure,
    identity::{Session, Vendor},
    reference::MessageRef,
    wire::sighting::{Sighting, State},
};
use rusqlite::{OptionalExtension, Row, ToSql, params};
use std::time::Duration;

/// The Agents whose current Sessions a command reports on.
pub(crate) enum Whom<'a> {
    /// The one that this Session acts as, and, with it, the past Session of this row.
    Acting(&'a Session, Option<i64>),
    /// All, or the one with this Name, or the Child of the Spawn with this UUID.
    Listed(Option<&'a str>),
    /// The Recipients of the Message with this UUID.
    SentTo(&'a str),
    /// The Recipients of the Requests that the Agent of this Session awaits a Reply to.
    AwaitedBy(&'a Session),
    /// The Recipients of these Requests, unless they were answered.
    Asked(&'a [MessageRef]),
    /// The Child of the Spawn with this UUID.
    Spawned(&'a str),
}

/// A Session to look for in herdr.
pub(crate) struct Sought {
    /// The row of the period in which it acts as its Agent.
    pub(crate) row: i64,
    pub(crate) vendor: Vendor,
    pub(crate) session: String,
    pub(crate) socket: String,
    /// Whether it was seen in that herdr.
    pub(crate) sighted: bool,
}

/// An answer to whether herdr shows a Session.
pub(crate) struct Look {
    pub(crate) sought: Sought,
    /// When herdr was asked. It answered for some moment from then on.
    pub(crate) asked: i64,
    pub(crate) answered: i64,
    pub(crate) found: Found,
}

pub(crate) enum Found {
    /// herdr shows it, in this pane if it is only one.
    Present(Option<InPane>),
    Absent,
}

pub(crate) struct InPane {
    pub(crate) pane: String,
    pub(crate) state: State,
}

impl Store {
    /// Finds the Sessions to look for, without those for which no herdr is known.
    pub(crate) fn sought(&self, whom: &Whom<'_>) -> Result<Vec<Sought>, Failure> {
        self.read(|transaction| {
            let select = |which: &str, parameters: &[&dyn ToSql]| {
                transaction
                    .prepare(&format!(
                        "SELECT id, vendor, session_id, herdr_socket, sighted_at IS NOT NULL
                         FROM sessions WHERE herdr_socket IS NOT NULL AND {which}"
                    ))?
                    .query_map(parameters, sought)?
                    .collect::<rusqlite::Result<Vec<_>>>()
            };
            Ok(match whom {
                Whom::Asked(requests) => {
                    let mut all = Vec::new();
                    for request in *requests {
                        all.extend(select(
                            &format!(
                                "closed_at IS NULL AND agent_id IN
                                     (SELECT recipients.agent_id FROM messages
                                      JOIN recipients ON message = messages.id
                                      WHERE messages.conversation = ?1 AND number = ?2
                                          AND {UNANSWERED})"
                            ),
                            params![request.conversation.0, request.number],
                        )?);
                    }
                    Ok(all)
                }
                Whom::Acting(Session { vendor, id, .. }, past) => select(
                    "(vendor = ?1 AND session_id = ?2 AND closed_at IS NULL OR id = ?3)",
                    params![vendor.as_str(), id.as_str(), past],
                ),
                Whom::Listed(name) => select(
                    "closed_at IS NULL AND (?1 IS NULL OR agent_id =
                         (SELECT id FROM agents WHERE name = ?1 AND retired_at IS NULL AND NOT reserved)
                         OR id = (SELECT session FROM spawns WHERE spawns.id = ?1))",
                    params![name],
                ),
                Whom::Spawned(spawn) => select(
                    "closed_at IS NULL AND id = (SELECT session FROM spawns WHERE spawns.id = ?1)",
                    params![spawn],
                ),
                Whom::SentTo(message) => select(
                    "closed_at IS NULL AND agent_id IN
                         (SELECT agent_id FROM recipients WHERE message = ?1)",
                    params![message],
                ),
                Whom::AwaitedBy(Session { vendor, id, .. }) => select(
                    &format!(
                        "closed_at IS NULL AND agent_id IN
                             (SELECT recipients.agent_id FROM sessions AS waiting
                              JOIN messages ON sender = waiting.agent_id AND kind = 'request'
                              JOIN recipients ON recipients.message = messages.id
                              WHERE waiting.vendor = ?1 AND waiting.session_id = ?2
                                  AND waiting.closed_at IS NULL AND {UNANSWERED})"
                    ),
                    params![vendor.as_str(), id.as_str()],
                ),
            }?)
        })
    }

    /// Records looks. One is worth nothing once the Session no longer is current, or says it is in
    /// another herdr. An absence says nothing of a Session that was never seen there, or that was
    /// seen there or gave a command since herdr was asked. It means Ended if one was observed this
    /// long before.
    pub(crate) fn record(&self, looks: &[Look], absence: Duration) -> Result<(), Failure> {
        let absence = i64::try_from(absence.as_millis()).unwrap_or(i64::MAX);
        self.write(|transaction| {
            for look in looks {
                let Sought { row, socket, .. } = &look.sought;
                match &look.found {
                    Found::Present(found) => {
                        let pane = found.as_ref().map(|found| &found.pane);
                        let state = found.as_ref().map(|found| found.state.as_str());
                        let current = transaction.execute(
                        // It clears an absence whenever that was, as the clock may have been set.
                        "UPDATE sessions SET last_seen_at = max(last_seen_at, ?3),
                             sighted_at = ?3, pane = ?4, herdr_state = ?5,
                             absent_since = NULL, stopped_at = NULL
                         WHERE id = ?1 AND closed_at IS NULL AND herdr_socket = ?2",
                        params![row, socket, look.answered, pane, state],
                    )?;
                        if current > 0 {
                            spawns::seen(transaction, *row, look.answered)?;
                        }
                    }
                    Found::Absent => drop(transaction.execute(
                        "UPDATE sessions SET absent_since = coalesce(absent_since, ?4),
                             stopped_at = iif(?3 - absent_since >= ?5, ?4, NULL)
                         WHERE id = ?1 AND closed_at IS NULL AND herdr_socket = ?2
                             AND stopped_at IS NULL AND sighted_at IS NOT NULL AND last_seen_at < ?3",
                        params![row, socket, look.asked, look.answered, absence],
                    )?),
                }
            }
            Ok(())
        })
    }
}

impl Store {
    /// What is known of the Recipient of the Message with this UUID.
    pub(crate) fn recipient_sighting(&self, message: &str) -> Result<Sighting, Failure> {
        self.read(|transaction| {
            let known = transaction
                .query_row(
                    &format!(
                        "SELECT {SIGHTING} FROM recipients
                         JOIN sessions ON sessions.agent_id = recipients.agent_id
                             AND closed_at IS NULL
                         WHERE message = ?1"
                    ),
                    [message],
                    |row| sighting(row, 0),
                )
                .optional()?;
            Ok(known.unwrap_or(Sighting::Unknown))
        })
    }
}

fn sought(row: &Row<'_>) -> rusqlite::Result<Sought> {
    Ok(Sought {
        row: row.get(0)?,
        vendor: parsed(row, 1, Vendor::parse)?,
        session: row.get(2)?,
        socket: row.get(3)?,
        sighted: row.get(4)?,
    })
}

/// The columns that [`sighting`] reads, of a current Session.
pub(super) const SIGHTING: &str =
    "sighted_at, herdr_state, absent_since, stopped_at IS NOT NULL, last_seen_at";

/// Reads a [`SIGHTING`] whose first column is this one.
pub(super) fn sighting(row: &Row<'_>, column: usize) -> rusqlite::Result<Sighting> {
    let sighted: Option<i64> = row.get(column)?;
    let absent: Option<i64> = row.get(column + 2)?;
    Ok(match (sighted, absent) {
        (Some(_), Some(_)) if row.get(column + 3)? => Sighting::Ended {
            last_seen: row.get(column + 4)?,
        },
        (Some(_), Some(since)) => Sighting::NotFound { since },
        (Some(at), None) => Sighting::Seen {
            at,
            state: match row.get::<_, Option<String>>(column + 1)? {
                Some(_) => Some(parsed(row, column + 1, State::parse)?),
                None => None,
            },
        },
        (None, _) => Sighting::Unknown,
    })
}
