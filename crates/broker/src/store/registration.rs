//! Giving a Session a Name.
use super::{Abort, Store, agents, no_randomness, spawns};
use crate::{
    clock,
    failure::Failure,
    identity::{Session, Vendor},
    ids,
    name::Name,
    paths::printable,
    wire::{
        agents::{HowBegan, HowClosed},
        register::{Change, Previous, Register, Registered, Running, Wanted},
    },
};
use rusqlite::{OptionalExtension, Transaction};

/// Which Agent a Session wants to be, with a Name that follows the rules.
enum Target {
    New(Option<Name>),
    Continue(Name),
    Replace(Name),
}

impl Target {
    fn parse(wanted: &Wanted) -> Result<Self, Failure> {
        Ok(match wanted {
            Wanted::New(name) => Self::New(name.as_deref().map(Name::parse).transpose()?),
            Wanted::Continue(name) => Self::Continue(Name::parse(name)?),
            Wanted::Replace(name) => Self::Replace(Name::parse(name)?),
        })
    }

    /// Whether an Agent with this Name is what is wanted.
    fn is(&self, name: &str) -> bool {
        match self {
            Self::New(wanted) => wanted.as_ref().is_none_or(|wanted| wanted.as_str() == name),
            Self::Continue(wanted) | Self::Replace(wanted) => wanted.as_str() == name,
        }
    }
}

impl Store {
    pub(crate) fn register(&self, request: &Register) -> Result<Registered, Failure> {
        let target = Target::parse(&request.wanted)?;
        let id = ids::uuid().map_err(no_randomness)?;
        let now = clock::now()?;
        let session = &request.session;
        let registered = self.command(session, now, |transaction| {
            let acting = match target {
                Target::New(_) => agents::acting(transaction, &request.session, now)?,
                Target::Continue(_) | Target::Replace(_) => {
                    agents::current(transaction, &request.session, now)?
                }
            };
            if let Some(acting) = &acting
                && target.is(&acting.name)
            {
                return Ok(Registered {
                    name: acting.name.clone(),
                    change: Change::Already,
                    left: None,
                });
            }
            let left = acting.map(|acting| acting.name);
            let (name, change) = match target {
                Target::New(name) => {
                    if let Some(current) = left {
                        return Err(Failure::refused(format!(
                            "this Session is already {current}. There is no renaming."
                        ))
                        .into());
                    }
                    let name = unheld(transaction, request.session.vendor, name)?;
                    create(transaction, &id, &name, Claim::Holds)?;
                    begin(
                        transaction,
                        &id,
                        session,
                        &request.directory,
                        HowBegan::Register,
                        now,
                    )?;
                    (name, Change::New)
                }
                Target::Continue(name) => {
                    let agent = takeable(transaction, &name, free)?;
                    move_away(transaction, &request.session, now)?;
                    let previous = close_current(transaction, &agent, HowClosed::Displaced, now)?;
                    begin(
                        transaction,
                        &agent,
                        session,
                        &request.directory,
                        HowBegan::Continue,
                        now,
                    )?;
                    (name, Change::Continued(previous))
                }
                Target::Replace(name) => {
                    let old = replaceable(transaction, &name, free)?;
                    move_away(transaction, &request.session, now)?;
                    let previous = retire(transaction, &old, now)?;
                    create(transaction, &id, &name, Claim::Holds)?;
                    begin(
                        transaction,
                        &id,
                        session,
                        &request.directory,
                        HowBegan::Replace,
                        now,
                    )?;
                    (name, Change::Replaced(previous))
                }
            };
            Ok(Registered {
                name: name.to_string(),
                change,
                left,
            })
        })?;
        let name = &registered.name;
        match registered.change {
            Change::Already => tracing::info!(name, "already registered"),
            Change::New => tracing::info!(agent = id, name, "registered"),
            Change::Continued(_) => tracing::info!(name, "continued"),
            Change::Replaced(_) => tracing::info!(agent = id, name, "replaced"),
        }
        Ok(registered)
    }
}

/// Makes sure that nobody holds a Name, or makes one up.
pub(super) fn unheld(
    transaction: &Transaction<'_>,
    vendor: Vendor,
    name: Option<Name>,
) -> Result<Name, Abort> {
    if let Some(name) = name {
        return match holder(transaction, &name)? {
            Some(holder) => Err(taken(&name, &holder).into()),
            None => Ok(name),
        };
    }
    loop {
        let name = Name::generate(vendor).map_err(no_randomness)?;
        if holder(transaction, &name)?.is_none() {
            return Ok(name);
        }
    }
}

/// What an Agent has of its Name.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Claim {
    Holds,
    /// It is to take it from the Agent that holds it.
    Reserves,
}

pub(super) fn create(
    transaction: &Transaction<'_>,
    agent: &str,
    name: &Name,
    claim: Claim,
) -> rusqlite::Result<()> {
    transaction.execute(
        "INSERT INTO agents (id, name, reserved) VALUES (?1, ?2, ?3)",
        (agent, name.as_str(), claim == Claim::Reserves),
    )?;
    Ok(())
}

/// Retires an Agent, and closes the period in which its current Session acts as it, if it has one.
pub(super) fn retire(
    transaction: &Transaction<'_>,
    agent: &str,
    now: i64,
) -> rusqlite::Result<Option<Previous>> {
    let previous = close_current(transaction, agent, HowClosed::Retired, now)?;
    transaction.execute(
        "UPDATE agents SET retired_at = ?2 WHERE id = ?1",
        (agent, now),
    )?;
    Ok(previous)
}

/// Starts a period in which a Session acts as an Agent, and returns its row.
pub(super) fn begin(
    transaction: &Transaction<'_>,
    agent: &str,
    session: &Session,
    directory: &str,
    how: HowBegan,
    now: i64,
) -> rusqlite::Result<i64> {
    transaction.query_row(
        "INSERT INTO sessions
             (agent_id, vendor, session_id, directory, started_at, last_seen_at,
              how_began, herdr_socket)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7)
         RETURNING id",
        (
            agent,
            session.vendor.as_str(),
            session.id.as_str(),
            directory,
            now,
            how.as_str(),
            &session.herdr,
        ),
        |row| row.get(0),
    )
}

/// Closes the period in which a Session acts as its Agent, if it has one, so that it can act as
/// another.
fn move_away(transaction: &Transaction<'_>, session: &Session, now: i64) -> rusqlite::Result<()> {
    transaction.execute(
        "UPDATE sessions SET closed_at = ?3, how_closed = ?4
         WHERE vendor = ?1 AND session_id = ?2 AND closed_at IS NULL",
        (
            session.vendor.as_str(),
            session.id.as_str(),
            now,
            HowClosed::Moved.as_str(),
        ),
    )?;
    Ok(())
}

/// Closes the period in which an Agent's current Session acts as it, if it has one.
fn close_current(
    transaction: &Transaction<'_>,
    agent: &str,
    how: HowClosed,
    now: i64,
) -> rusqlite::Result<Option<Previous>> {
    transaction
        .query_row(
            "UPDATE sessions SET closed_at = ?2, how_closed = ?3
             WHERE agent_id = ?1 AND closed_at IS NULL
             RETURNING session_id, last_seen_at, id, absent_since IS NOT NULL",
            (agent, now, how.as_str()),
            |row| {
                Ok(Previous {
                    session: row.get(0)?,
                    last_seen: row.get(1)?,
                    row: row.get(2)?,
                    running: if row.get(3)? {
                        Running::NotFound
                    } else {
                        Running::Unknown
                    },
                })
            },
        )
        .optional()
}

/// The Agent that holds a Name, and when and where it was last seen.
struct Holder {
    agent: String,
    last_seen: i64,
    directory: String,
}

fn holder(transaction: &Transaction<'_>, name: &Name) -> rusqlite::Result<Option<Holder>> {
    transaction
        .query_row(
            "SELECT agents.id, last_seen_at, directory FROM agents
             JOIN sessions ON sessions.agent_id = agents.id
             WHERE name = ?1 AND retired_at IS NULL AND NOT reserved
             ORDER BY last_seen_at DESC LIMIT 1",
            [name.as_str()],
            |row| {
                Ok(Holder {
                    agent: row.get(0)?,
                    last_seen: row.get(1)?,
                    directory: row.get(2)?,
                })
            },
        )
        .optional()
}

/// The Agent that holds a Name which may be taken over, or else this refusal of a free one.
fn takeable(
    transaction: &Transaction<'_>,
    name: &Name,
    free: fn(&Name) -> Failure,
) -> Result<String, Abort> {
    let agent = holder(transaction, name)?.ok_or_else(|| free(name))?.agent;
    if spawns::is_hidden(transaction, &agent)? {
        return Err(agents::being_spawned(name.as_str()).into());
    }
    Ok(agent)
}

/// The same for an Agent that may be Retired, which no Child is about to replace.
pub(super) fn replaceable(
    transaction: &Transaction<'_>,
    name: &Name,
    free: fn(&Name) -> Failure,
) -> Result<String, Abort> {
    let agent = takeable(transaction, name, free)?;
    let reserved: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM agents WHERE name = ?1 AND reserved)",
        [name.as_str()],
        |row| row.get(0),
    )?;
    if reserved {
        return Err(agents::being_spawned(name.as_str()).into());
    }
    Ok(agent)
}

fn taken(name: &Name, holder: &Holder) -> Failure {
    Failure::refused(format!(
        "{name} is taken, last seen {} in {}. Choose another Name. \
         If you were {name} before /clear: broker register --continue {name}",
        clock::local(holder.last_seen),
        printable(&holder.directory)
    ))
}

fn free(name: &Name) -> Failure {
    Failure::refused(format!(
        "nobody is called {name}. To take it: broker register --name {name}"
    ))
}

#[cfg(test)]
mod tests {
    use crate::store::{Abort, Store};
    use std::time::Duration;

    /// The commands never break these rules, so only statements made to break them show that the
    /// database enforces them too.
    #[test]
    fn the_database_refuses_a_second_current_session_or_agent() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path(), Duration::from_secs(5)).unwrap();
        let session = |agent: &str, vendor: &str, session: &str, closed: &str| {
            store.write(|transaction| {
                transaction
                    .execute_batch(&format!(
                        "INSERT INTO sessions (agent_id, vendor, session_id, directory, started_at,
                             last_seen_at, how_began, closed_at, how_closed)
                         VALUES ('{agent}', '{vendor}', '{session}', '/', 1, 1, 'register', {closed})"
                    ))
                    .map_err(Abort::Sqlite)
            })
        };
        let refused = |result: Result<(), crate::Failure>, columns: &str| {
            let message = result.unwrap_err().message;
            let expected = format!("UNIQUE constraint failed: {columns}");
            assert!(message.contains(&expected), "{message}");
        };
        store
            .write(|transaction| {
                transaction
                    .execute_batch(
                        "INSERT INTO agents (id, name) VALUES ('a', 'one'), ('b', 'two')",
                    )
                    .map_err(Abort::Sqlite)
            })
            .unwrap();
        session("a", "claude", "s1", "NULL, NULL").unwrap();
        refused(
            session("b", "claude", "s1", "NULL, NULL"),
            "sessions.vendor, sessions.session_id",
        );
        refused(
            session("a", "claude", "s2", "NULL, NULL"),
            "sessions.agent_id",
        );
        // Neither a past period nor another vendor's Session is in the way.
        session("b", "claude", "s1", "2, 'moved'").unwrap();
        session("b", "pi", "s1", "NULL, NULL").unwrap();
    }
}
