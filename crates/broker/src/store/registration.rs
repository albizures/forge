//! Giving a Session a Name.
use super::{Abort, Store, agents, no_randomness, registrations, spawns};
use crate::{
    clock,
    failure::Failure,
    identity::{Session, SessionKind},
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

/// A registration that is stored.
pub(crate) struct Accepted {
    pub(crate) registered: Registered,
    /// The row of the period of the Session that lost its Name just now.
    pub(crate) past: Option<i64>,
}

/// What a registration may need, made outside the transaction.
struct Made {
    /// The UUID of a new Agent.
    id: String,
    names: Vec<Name>,
}

impl Store {
    /// Registers the caller's Session, which is the one of a token holder if it gave a token.
    pub(crate) fn register(
        &self,
        request: &Register,
        session: &Session,
    ) -> Result<Accepted, Failure> {
        let target = Target::parse(&request.wanted)?;
        if session.vendor == SessionKind::Token && !matches!(target, Target::New(_)) {
            return Err(Failure::refused(
                "a token holder is only ever the Agent its token is bound to, so --continue and --replace are not for it.",
            )
            .next("forge-broker register"));
        }
        let made = Made {
            id: ids::uuid().map_err(no_randomness)?,
            names: make_up(session.vendor)?,
        };
        let now = clock::now()?;
        let mut again = false;
        let accepted = self.command(session, now, |transaction| {
            // Whoever holds the Name by now.
            if let Some(registered) = registrations::find(transaction, request, session)? {
                agents::current(transaction, session, now)?;
                again = true;
                return Ok(Accepted {
                    registered,
                    past: None,
                });
            }
            let accepted = accept(transaction, request, session, target, &made, now)?;
            registrations::insert(transaction, request, session, &accepted)?;
            Ok(accepted)
        })?;
        let (registration, name) = (&request.id, &accepted.registered.name);
        match accepted.registered.change {
            _ if again => tracing::info!(registration, name, "told again"),
            Change::Already => tracing::info!(registration, name, "already registered"),
            Change::New => tracing::info!(registration, agent = made.id, name, "registered"),
            Change::Continued(_) => tracing::info!(registration, name, "continued"),
            Change::Replaced(_) => {
                tracing::info!(registration, agent = made.id, name, "replaced");
            }
        }
        Ok(accepted)
    }
}

fn accept(
    transaction: &Transaction<'_>,
    request: &Register,
    session: &Session,
    target: Target,
    made: &Made,
    now: i64,
) -> Result<Accepted, Abort> {
    let acting = match target {
        Target::New(_) => agents::acting(transaction, session, now)?,
        Target::Continue(_) | Target::Replace(_) => agents::current(transaction, session, now)?,
    };
    if let Some(acting) = &acting
        && target.is(&acting.name)
    {
        return Ok(Accepted {
            registered: Registered {
                name: acting.name.clone(),
                change: Change::Already,
                left: None,
            },
            past: None,
        });
    }
    let left = acting.map(|acting| acting.name);
    let begin = |agent: &str, how| begin(transaction, agent, session, &request.directory, how, now);
    let (name, change, past) = match target {
        Target::New(name) => {
            if let Some(current) = left {
                return Err(Failure::refused(format!(
                    "this Session is already {current}. There is no renaming."
                ))
                .into());
            }
            let name = match session.vendor {
                SessionKind::Token => unheld_for_token(transaction, name, &made.names)?,
                SessionKind::Claude | SessionKind::Pi => unheld(transaction, name, &made.names)?,
            };
            create(transaction, &made.id, &name, Claim::Holds)?;
            if session.vendor == SessionKind::Token {
                // Bound for good: its one Session is the Principal's.
                transaction.execute(
                    "UPDATE agents SET principal = ?2 WHERE id = ?1",
                    (&made.id, session.id.as_str()),
                )?;
            }
            begin(&made.id, HowBegan::Register)?;
            (name, Change::New, None)
        }
        Target::Continue(name) => {
            let agent = takeable(transaction, &name, free)?;
            if is_bound(transaction, &agent)? {
                return Err(bound(&name).into());
            }
            move_away(transaction, session, now)?;
            let lost = close_current(transaction, &agent, HowClosed::Displaced, now)?;
            begin(&agent, HowBegan::Continue)?;
            let (past, previous) = lost.unzip();
            (name, Change::Continued(previous), past)
        }
        Target::Replace(name) => {
            let old = replaceable(transaction, &name, free)?;
            move_away(transaction, session, now)?;
            let lost = retire(transaction, &old, now)?;
            create(transaction, &made.id, &name, Claim::Holds)?;
            begin(&made.id, HowBegan::Replace)?;
            let (past, previous) = lost.unzip();
            (name, Change::Replaced(previous), past)
        }
    };
    Ok(Accepted {
        registered: Registered {
            name: name.to_string(),
            change,
            left,
        },
        past,
    })
}

/// How many Names are made up, of which the first is all but always free.
const MADE_UP: usize = 16;

/// Makes up Names, outside the transaction that may take one.
pub(super) fn make_up(kind: SessionKind) -> Result<Vec<Name>, Failure> {
    (0..MADE_UP)
        .map(|_| Name::generate(kind).map_err(no_randomness))
        .collect()
}

/// Makes sure that nobody holds a Name, or takes the first of those made up that nobody holds.
pub(super) fn unheld(
    transaction: &Transaction<'_>,
    name: Option<Name>,
    made_up: &[Name],
) -> Result<Name, Abort> {
    if let Some(name) = name {
        return match holder(transaction, &name)? {
            Some(holder) => {
                let bound = is_bound(transaction, &holder.agent)?;
                Err(taken(&name, &holder, bound).into())
            }
            None => Ok(name),
        };
    }
    for name in made_up {
        if holder(transaction, name)?.is_none() {
            return Ok(name.clone());
        }
    }
    Err(Failure::refused("every Name made up is taken. Give one, or run this again.").into())
}

/// The same for a token holder, which cannot take a Name over and is told to take a made-up one.
fn unheld_for_token(
    transaction: &Transaction<'_>,
    name: Option<Name>,
    made_up: &[Name],
) -> Result<Name, Abort> {
    if let Some(name) = &name
        && holder(transaction, name)?.is_some()
    {
        return Err(Failure::refused(format!(
            "{name} is taken by another Agent. Register without --name to be given a Name."
        ))
        .next("forge-broker register")
        .into());
    }
    unheld(transaction, name, made_up)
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
) -> rusqlite::Result<Option<(i64, Previous)>> {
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

/// Closes the period in which an Agent's current Session acts as it, if it has one, and returns its
/// row.
fn close_current(
    transaction: &Transaction<'_>,
    agent: &str,
    how: HowClosed,
    now: i64,
) -> rusqlite::Result<Option<(i64, Previous)>> {
    transaction
        .query_row(
            "UPDATE sessions SET closed_at = ?2, how_closed = ?3
             WHERE agent_id = ?1 AND closed_at IS NULL
             RETURNING session_id, last_seen_at, id, absent_since IS NOT NULL",
            (agent, now, how.as_str()),
            |row| {
                let previous = Previous {
                    session: row.get(0)?,
                    last_seen: row.get(1)?,
                    running: if row.get(3)? {
                        Running::NotFound
                    } else {
                        Running::Unknown
                    },
                };
                Ok((row.get(2)?, previous))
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

/// Whether an Agent is bound to an Identity Token's Principal, which no host Session may act as.
fn is_bound(transaction: &Transaction<'_>, agent: &str) -> rusqlite::Result<bool> {
    transaction.query_row(
        "SELECT principal IS NOT NULL FROM agents WHERE id = ?1",
        [agent],
        |row| row.get(0),
    )
}

fn bound(name: &Name) -> Failure {
    Failure::refused(format!(
        "{name} is bound to an Identity Token, and only a process holding it acts as {name}. \
         To take the Name from it: forge-broker register --replace {name}"
    ))
}

/// No Session continues a bound Agent, so its holder is not told how to.
fn taken(name: &Name, holder: &Holder, bound: bool) -> Failure {
    let seen = format!(
        "{name} is taken, last seen {} in {}",
        clock::local(holder.last_seen),
        printable(&holder.directory)
    );
    Failure::refused(if bound {
        format!("{seen}, and bound to an Identity Token. Choose another Name.")
    } else {
        format!(
            "{seen}. Choose another Name. \
             If you were {name} before /clear: forge-broker register --continue {name}"
        )
    })
}

fn free(name: &Name) -> Failure {
    Failure::refused(format!(
        "nobody is called {name}. To take it: forge-broker register --name {name}"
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
