//! Looking Agents up.
use super::{
    Abort, Store,
    sightings::{self, SIGHTING},
    spawns,
};
use crate::{
    clock,
    failure::{Failure, Word},
    identity::{Session, SessionKind},
    ids::is_uuid,
    waits::Waits,
    wire::{
        agents::{AgentRow, HowBegan, HowClosed, SessionRow},
        sighting::{Route, Sighting},
    },
};
use forge_identity::Principal;
use rusqlite::{OptionalExtension, Row, Transaction, types::Type};

/// The Agent a caller acts as.
pub(super) struct Acting {
    /// The Agent's UUID.
    pub(super) agent: String,
    /// The row of this period in which its Session acts as it.
    pub(super) session: i64,
    pub(super) name: String,
}

/// Finds the Agent a Session acts as, and records that it was seen, and in which herdr. A Session that was displaced
/// fails. A command that names its Session starts here.
pub(super) fn acting(
    transaction: &Transaction<'_>,
    session: &Session,
    now: i64,
) -> Result<Option<Acting>, Abort> {
    match current(transaction, session, now)? {
        Some(acting) => Ok(Some(acting)),
        None => match displaced(transaction, session)? {
            Some(failure) => Err(failure.into()),
            None => Ok(None),
        },
    }
}

/// Does the same for a Session that may have been displaced, since it is taking a Name over.
pub(super) fn current(
    transaction: &Transaction<'_>,
    session: &Session,
    now: i64,
) -> rusqlite::Result<Option<Acting>> {
    let found = transaction
        .query_row(
            // A sighting is kept only while it was in the herdr that the Session says it is in.
            // Absences are not kept, so that the Session has not Ended.
            "UPDATE sessions SET last_seen_at = max(last_seen_at, ?3),
                 herdr_socket = coalesce(?4, herdr_socket),
                 sighted_at = iif(herdr_socket IS ?4, sighted_at, NULL),
                 pane = iif(herdr_socket IS ?4, pane, NULL),
                 herdr_state = iif(herdr_socket IS ?4, herdr_state, NULL),
                 absent_since = NULL, stopped_at = NULL
             WHERE vendor = ?1 AND session_id = ?2 AND closed_at IS NULL
             RETURNING agent_id, id, (SELECT name FROM agents WHERE agents.id = agent_id)",
            (
                session.vendor.as_str(),
                session.id.as_str(),
                now,
                &session.herdr,
            ),
            |row| {
                Ok(Acting {
                    agent: row.get(0)?,
                    session: row.get(1)?,
                    name: row.get(2)?,
                })
            },
        )
        .optional()?;
    if let Some(acting) = &found {
        spawns::seen(transaction, acting.session, now)?;
    }
    Ok(found)
}

/// What to tell a Session that lost its Agent to another Session and has not acted since. Once
/// that Agent is Retired, the Session is merely unregistered.
fn displaced(
    transaction: &Transaction<'_>,
    session: &Session,
) -> rusqlite::Result<Option<Failure>> {
    let lost = transaction
        .query_row(
            "SELECT how_closed = 'displaced' AND retired_at IS NULL, name,
                 (SELECT current.session_id FROM sessions AS current
                  WHERE current.agent_id = agents.id AND current.closed_at IS NULL)
             FROM sessions JOIN agents ON agents.id = agent_id
             WHERE vendor = ?1 AND session_id = ?2
             ORDER BY sessions.id DESC LIMIT 1",
            (session.vendor.as_str(), session.id.as_str()),
            |row| {
                let displaced: bool = row.get(0)?;
                Ok(displaced.then_some((row.get(1)?, row.get(2)?)))
            },
        )
        .optional()?
        .flatten();
    let Some((name, acts)): Option<(String, Option<String>)> = lost else {
        return Ok(None);
    };
    Ok(Some(taken_over(&name, acts)))
}

impl Store {
    /// Records that the holder of a token naming this Principal was seen, whatever it asks for,
    /// if its Principal is bound to an Agent. Its one Session is current until that is Retired.
    pub(crate) fn token_seen(&self, principal: &Principal, now: i64) -> Result<(), Failure> {
        self.write(|transaction| {
            transaction.execute(
                "UPDATE sessions SET last_seen_at = max(last_seen_at, ?3)
                 WHERE vendor = ?1 AND session_id = ?2 AND closed_at IS NULL",
                (SessionKind::Token.as_str(), principal.to_string(), now),
            )?;
            Ok(())
        })
    }
}

/// What a Session is to do that lost its Agent.
const STOP: &str = "stop using the broker and tell your user.";

fn taken_over(name: &str, acts: Option<String>) -> Failure {
    let message = match acts {
        Some(session) => format!("Session {session} now acts as {name}."),
        None => format!("another Session took {name} over, and none acts as {name} now."),
    };
    Failure::new(Word::Displaced, message).next(STOP)
}

fn not_registered() -> Failure {
    Failure::new(Word::NotRegistered, "this Session has no Name.")
        .next("forge-broker register --name <name>")
}

/// Fails unless a Session still acts as the Agent it did, and says who acts as that now. Records
/// nothing.
pub(super) fn still_acting(
    transaction: &Transaction<'_>,
    session: &Session,
    agent: &str,
) -> Result<(), Abort> {
    let acts_as: Option<(String, String)> = transaction
        .query_row(
            "SELECT agents.id, name FROM sessions JOIN agents ON agents.id = agent_id
             WHERE vendor = ?1 AND session_id = ?2 AND closed_at IS NULL",
            (session.vendor.as_str(), session.id.as_str()),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let moved_to = match acts_as {
        Some((id, _)) if id == agent => return Ok(()),
        Some((_, name)) => Some(name),
        None => None,
    };
    let left: Option<(String, Option<i64>, Option<String>)> = transaction
        .query_row(
            "SELECT name, retired_at,
                 (SELECT session_id FROM sessions WHERE agent_id = agents.id AND closed_at IS NULL)
             FROM agents WHERE id = ?1",
            [agent],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((name, retired, acts)) = left else {
        return Err(not_registered().into());
    };
    Err(match (retired, moved_to) {
        (Some(retired), _) => Failure::new(
            Word::AgentRetired,
            format!("{name} was replaced at {}.", clock::local(retired)),
        )
        .next(STOP),
        (None, None) => taken_over(&name, acts),
        (None, Some(other)) => Failure::new(
            Word::Displaced,
            match acts {
                Some(session) => {
                    format!("this Session now acts as {other}, and Session {session} as {name}.")
                }
                None => format!("this Session now acts as {other}, and none as {name}."),
            },
        ),
    }
    .into())
}

/// Like [`acting`], for commands that only an Agent may give.
pub(super) fn registered(
    transaction: &Transaction<'_>,
    session: &Session,
    now: i64,
) -> Result<Acting, Abort> {
    acting(transaction, session, now)?.ok_or_else(|| not_registered().into())
}

/// An Agent that can be sent to.
pub(super) struct Recipient {
    /// The Agent's UUID.
    pub(super) agent: String,
    pub(super) name: String,
    pub(super) has_session: bool,
}

/// Looks an Agent up in order to send to it, and refuses one that is Retired or hidden.
pub(super) fn recipient(transaction: &Transaction<'_>, agent: String) -> Result<Recipient, Abort> {
    let (name, retired, has_session): (String, Option<i64>, bool) = transaction.query_row(
        "SELECT name, retired_at,
             EXISTS (SELECT 1 FROM sessions WHERE agent_id = agents.id AND closed_at IS NULL)
         FROM agents WHERE id = ?1",
        [&agent],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if spawns::is_hidden(transaction, &agent)? {
        return Err(being_spawned(&name).into());
    }
    match retired {
        Some(retired) => Err(Failure::new(
            Word::RecipientRetired,
            format!("{name} was replaced at {}.", clock::local(retired)),
        )
        .into()),
        None => Ok(Recipient {
            agent,
            name,
            has_session,
        }),
    }
}

/// The Agent that holds a Name.
pub(super) fn named(transaction: &Transaction<'_>, name: &str) -> Result<String, Abort> {
    transaction
        .query_row(
            "SELECT id FROM agents WHERE name = ?1 AND retired_at IS NULL AND NOT reserved",
            [name],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| nobody(name).into())
}

impl Store {
    /// Lists Agents, those seen last first, or those with this Name and their Session history. A
    /// Spawn's UUID stands for its Child, which may be hidden. One counts as seen in herdr only if
    /// it was since this time.
    pub(crate) fn agents(
        &self,
        name: Option<&str>,
        retired: bool,
        since: i64,
        waits: &Waits,
    ) -> Result<Vec<AgentRow>, Failure> {
        self.read(|transaction| {
            if let Some(id) = name
                && let Some(failed) = spawns::failed(transaction, id)?
            {
                return Err(failed.failure().into());
            }
            let mut statement = transaction.prepare(&format!(
                "SELECT agents.id, agents.name, sessions.vendor, sessions.directory, last_seen_at, agents.retired_at,
                     closed_at IS NULL, sessions.herdr_socket, sessions.pane, {SIGHTING},
                     spawns.id IS NOT NULL, (SELECT name FROM agents AS parents WHERE parents.id = parent),
                     agents.principal
                 FROM agents
                 JOIN sessions ON sessions.id =
                     (SELECT id FROM sessions AS latest WHERE latest.agent_id = agents.id
                      ORDER BY closed_at IS NULL DESC, id DESC LIMIT 1)
                 LEFT JOIN spawns ON child = agents.id
                 WHERE spawns.id = ?1
                     OR (spawns.id IS NULL OR shown_at IS NOT NULL)
                         AND (?2 OR agents.retired_at IS NULL)
                         AND (?1 IS NULL OR agents.name = ?1)
                 ORDER BY agents.retired_at IS NOT NULL, last_seen_at DESC, agents.name"
            ))?;
            let mut rows = statement
                .query_map((name, retired), |row| agent_row(row, since))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (agent, row) in &mut rows {
                row.waiting = waits.any(agent);
            }
            if let Some(name) = name {
                if rows.is_empty() {
                    return Err(Abort::Failure(if is_uuid(name) {
                        Failure::refused(format!("no Spawn {name} was stored."))
                    } else {
                        nobody(name)
                    }));
                }
                for (agent, row) in &mut rows {
                    row.sessions = history(transaction, agent)?;
                    row.spawn = spawns::of(transaction, agent)?;
                }
            }
            Ok(rows.into_iter().map(|(_, row)| row).collect())
        })
    }
}

/// Reads an Agent's ID and Name, and what is known of its current or latest Session.
fn agent_row(row: &Row<'_>, since: i64) -> rusqlite::Result<(String, AgentRow)> {
    let has_session = row.get(6)?;
    let (sighting, route) = if has_session {
        let socket: Option<String> = row.get(7)?;
        let at: Option<i64> = row.get(9)?;
        let pane = row.get(8)?;
        let route = socket
            .zip(at)
            .map(|(socket, at)| Route { socket, pane, at });
        let sighting = match sightings::sighting(row, 9)? {
            Sighting::Seen { at, .. } if at < since => Sighting::Unknown,
            sighting => sighting,
        };
        (sighting, route)
    } else {
        (Sighting::Unknown, None)
    };
    let agent = AgentRow {
        name: row.get(1)?,
        vendor: parsed(row, 2, SessionKind::parse)?,
        directory: row.get(3)?,
        last_seen: row.get(4)?,
        retired: row.get(5)?,
        has_session,
        sighting,
        route,
        waiting: false,
        parent: if row.get(14)? {
            let agent: Option<String> = row.get(15)?;
            Some(agent.unwrap_or_else(|| "Operator".to_owned()))
        } else {
            None
        },
        principal: row.get(16)?,
        sessions: Vec::new(),
        spawn: None,
    };
    Ok((row.get(0)?, agent))
}

fn history(transaction: &Transaction<'_>, agent: &str) -> rusqlite::Result<Vec<SessionRow>> {
    transaction
        .prepare(
            "SELECT session_id, vendor, directory, last_seen_at, started_at, how_began,
                 closed_at, how_closed
             FROM sessions WHERE agent_id = ?1 ORDER BY id DESC",
        )?
        .query_map([agent], |row| {
            let closed: Option<i64> = row.get(6)?;
            Ok(SessionRow {
                session: row.get(0)?,
                vendor: parsed(row, 1, SessionKind::parse)?,
                directory: row.get(2)?,
                last_seen: row.get(3)?,
                began: (row.get(4)?, parsed(row, 5, HowBegan::parse)?),
                closed: closed
                    .map(|closed| {
                        Ok::<_, rusqlite::Error>((closed, parsed(row, 7, HowClosed::parse)?))
                    })
                    .transpose()?,
            })
        })?
        .collect()
}

/// Reads a word that must be one of those this broker stores.
pub(super) fn parsed<T>(
    row: &Row<'_>,
    column: usize,
    parse: fn(&str) -> Option<T>,
) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    parse(&text).ok_or_else(|| unknown_value(column, &text))
}

pub(super) fn unknown_value(column: usize, text: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        Type::Text,
        format!("unknown value {text}").into(),
    )
}

/// What is said of a Child that is hidden.
pub(super) fn being_spawned(name: &str) -> Failure {
    Failure::refused(format!("{name} is being spawned, and cannot be used yet."))
}

fn nobody(name: &str) -> Failure {
    Failure::refused(format!(
        "nobody is called {}. forge-broker agents lists Names.",
        crate::paths::printable(name)
    ))
}
