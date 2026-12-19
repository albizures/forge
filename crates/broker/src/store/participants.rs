//! Looking Participants up.
use super::{Abort, Attending, Store};
use crate::{
    clock,
    failure::{Failure, Word},
    identity::{Session, SessionId, SessionKind},
    wire::participants::{HowBegan, HowClosed, ParticipantRow, SessionRow},
};
use forge_identity::Principal;
use rusqlite::{OptionalExtension, Row, Transaction, types::Type};

/// The Participant a caller acts as.
pub(super) struct Acting {
    /// The Participant's UUID.
    pub(super) participant: String,
    /// The row of this period in which its Session acts as it.
    pub(super) session: i64,
    pub(super) name: String,
}

/// Finds the Participant a Session acts as, and records that it was seen. A Session that was displaced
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
    transaction
        .query_row(
            "UPDATE sessions SET last_seen_at = max(last_seen_at, ?3)
             WHERE vendor = ?1 AND session_id = ?2 AND closed_at IS NULL
             RETURNING participant_id, id, (SELECT name FROM participants WHERE participants.id = participant_id)",
            (session.vendor.as_str(), session.id.as_str(), now),
            |row| {
                Ok(Acting {
                    participant: row.get(0)?,
                    session: row.get(1)?,
                    name: row.get(2)?,
                })
            },
        )
        .optional()
}

/// The same as [`current`], recording nothing: what asks was not the agent.
fn unseen(
    transaction: &Transaction<'_>,
    session: &Session,
) -> rusqlite::Result<Option<(String, String)>> {
    transaction
        .query_row(
            "SELECT participants.id, name FROM sessions JOIN participants ON participants.id = participant_id
             WHERE vendor = ?1 AND session_id = ?2 AND closed_at IS NULL",
            (session.vendor.as_str(), session.id.as_str()),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

/// Finds the UUID of the Participant a Session acts as, and fails as [`registered`] does. Records
/// nothing.
pub(super) fn registered_unseen(
    transaction: &Transaction<'_>,
    session: &Session,
) -> Result<String, Abort> {
    match unseen(transaction, session)? {
        Some((participant, _)) => Ok(participant),
        None => Err(displaced(transaction, session)?
            .unwrap_or_else(not_registered)
            .into()),
    }
}

/// What to tell a Session that lost its Participant to another Session and has not acted since. Once
/// that Participant is Retired, the Session is merely unregistered.
fn displaced(
    transaction: &Transaction<'_>,
    session: &Session,
) -> rusqlite::Result<Option<Failure>> {
    let lost = transaction
        .query_row(
            "SELECT how_closed = 'displaced' AND retired_at IS NULL, name,
                 (SELECT current.session_id FROM sessions AS current
                  WHERE current.participant_id = participants.id AND current.closed_at IS NULL)
             FROM sessions JOIN participants ON participants.id = participant_id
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
    /// if its Principal is bound to a Participant. Its one Session is current until that is Retired.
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

/// What a Session is to do that lost its Participant.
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

/// Fails unless a Session still acts as the Participant it did, and says who acts as that now. Records
/// nothing.
pub(super) fn still_acting(
    transaction: &Transaction<'_>,
    session: &Session,
    participant: &str,
) -> Result<(), Abort> {
    let moved_to = match unseen(transaction, session)? {
        Some((id, _)) if id == participant => return Ok(()),
        Some((_, name)) => Some(name),
        None => None,
    };
    let left: Option<(String, Option<i64>, Option<String>)> = transaction
        .query_row(
            "SELECT name, retired_at,
                 (SELECT session_id FROM sessions WHERE participant_id = participants.id AND closed_at IS NULL)
             FROM participants WHERE id = ?1",
            [participant],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((name, retired, acts)) = left else {
        return Err(not_registered().into());
    };
    Err(match (retired, moved_to) {
        (Some(retired), _) => Failure::new(
            Word::ParticipantRetired,
            format!("{name} was Retired at {}.", clock::local(retired)),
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

/// Like [`acting`], for commands that only a Participant may give.
pub(super) fn registered(
    transaction: &Transaction<'_>,
    session: &Session,
    now: i64,
) -> Result<Acting, Abort> {
    acting(transaction, session, now)?.ok_or_else(|| not_registered().into())
}

/// A Participant that can be sent to.
pub(super) struct Recipient {
    /// The Participant's UUID.
    pub(super) participant: String,
    pub(super) name: String,
    /// The one that acts as it now.
    pub(super) session: Option<Session>,
}

/// Looks a Participant up in order to send to it, and refuses one that is Retired.
pub(super) fn recipient(
    transaction: &Transaction<'_>,
    participant: String,
) -> Result<Recipient, Abort> {
    let (name, retired): (String, Option<i64>) = transaction.query_row(
        "SELECT name, retired_at FROM participants WHERE id = ?1",
        [&participant],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    match retired {
        Some(retired) => Err(Failure::new(
            Word::RecipientRetired,
            format!("{name} was Retired at {}.", clock::local(retired)),
        )
        .into()),
        None => Ok(Recipient {
            session: session_of(transaction, &participant)?,
            participant,
            name,
        }),
    }
}

/// The Session that acts as a Participant now.
fn session_of(
    transaction: &Transaction<'_>,
    participant: &str,
) -> rusqlite::Result<Option<Session>> {
    transaction
        .query_row(
            "SELECT vendor, session_id FROM sessions WHERE participant_id = ?1 AND closed_at IS NULL",
            [participant],
            |row| {
                Ok(Session {
                    vendor: parsed(row, 0, SessionKind::parse)?,
                    id: parsed(row, 1, SessionId::parse)?,
                })
            },
        )
        .optional()
}

/// The Participant that holds a Name.
pub(super) fn named(transaction: &Transaction<'_>, name: &str) -> Result<String, Abort> {
    transaction
        .query_row(
            "SELECT id FROM participants WHERE name = ?1 AND retired_at IS NULL",
            [name],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| nobody(name).into())
}

impl Store {
    /// Lists Participants, those seen last first, or those with this Name and their Session history.
    pub(crate) fn participants(
        &self,
        name: Option<&str>,
        retired: bool,
        attending: &Attending<'_>,
    ) -> Result<Vec<ParticipantRow>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare(
                "SELECT participants.id, participants.name, sessions.vendor, sessions.directory, last_seen_at,
                     participants.retired_at, closed_at IS NULL, participants.principal, sessions.session_id
                 FROM participants
                 JOIN sessions ON sessions.id =
                     (SELECT id FROM sessions AS latest WHERE latest.participant_id = participants.id
                      ORDER BY closed_at IS NULL DESC, id DESC LIMIT 1)
                 WHERE (?2 OR participants.retired_at IS NULL) AND (?1 IS NULL OR participants.name = ?1)
                 ORDER BY participants.retired_at IS NOT NULL, last_seen_at DESC, participants.name",
            )?;
            let mut rows = statement
                .query_map((name, retired), participant_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (participant, session, row) in &mut rows {
                row.waiting = attending.waits.any(participant);
                row.takes_notices =
                    row.has_session && attending.listeners.taking(session).is_some();
            }
            if let Some(name) = name {
                if rows.is_empty() {
                    return Err(nobody(name).into());
                }
                for (participant, _, row) in &mut rows {
                    row.sessions = history(transaction, participant)?;
                }
            }
            Ok(rows.into_iter().map(|(_, _, row)| row).collect())
        })
    }
}

/// Reads a Participant's UUID, its current or latest Session, and what is known of both.
fn participant_row(row: &Row<'_>) -> rusqlite::Result<(String, Session, ParticipantRow)> {
    let vendor = parsed(row, 2, SessionKind::parse)?;
    let session = Session {
        vendor,
        id: parsed(row, 8, SessionId::parse)?,
    };
    let participant = ParticipantRow {
        name: row.get(1)?,
        vendor,
        directory: row.get(3)?,
        last_seen: row.get(4)?,
        retired: row.get(5)?,
        has_session: row.get(6)?,
        waiting: false,
        takes_notices: false,
        principal: row.get(7)?,
        sessions: Vec::new(),
    };
    Ok((row.get(0)?, session, participant))
}

fn history(transaction: &Transaction<'_>, participant: &str) -> rusqlite::Result<Vec<SessionRow>> {
    transaction
        .prepare(
            "SELECT session_id, vendor, directory, last_seen_at, started_at, how_began,
                 closed_at, how_closed
             FROM sessions WHERE participant_id = ?1 ORDER BY id DESC",
        )?
        .query_map([participant], |row| {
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

fn nobody(name: &str) -> Failure {
    Failure::refused(format!(
        "nobody is called {}. forge-broker participants lists Names.",
        crate::paths::printable(name)
    ))
}
