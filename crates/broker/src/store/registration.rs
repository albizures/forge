//! Giving a Session a Name.
use super::{Store, agents};
use crate::{
    clock,
    failure::{Failure, Word},
    ids,
    name::Name,
    paths::printable,
    wire::register::{Register, Registered},
};
use rusqlite::{OptionalExtension, Transaction};

impl Store {
    pub(crate) fn register(&self, request: &Register) -> Result<Registered, Failure> {
        let wanted = request.name.as_deref().map(Name::parse).transpose()?;
        let id = ids::uuid().map_err(no_randomness)?;
        let now = clock::now();
        let registered = self.write(|transaction| {
            if let Some(acting) = agents::acting(transaction, &request.session, now)? {
                return match wanted {
                    Some(wanted) if wanted.as_str() != acting.name => {
                        Err(Failure::refused(format!(
                            "this Session is already {}. There is no renaming.",
                            acting.name
                        ))
                        .into())
                    }
                    _ => Ok(Registered {
                        name: acting.name,
                        already: true,
                    }),
                };
            }
            let name = match wanted {
                Some(name) => match holder(transaction, &name)? {
                    Some(holder) => return Err(taken(&name, &holder).into()),
                    None => name,
                },
                None => loop {
                    let name = Name::generate(request.session.vendor).map_err(no_randomness)?;
                    if holder(transaction, &name)?.is_none() {
                        break name;
                    }
                },
            };
            transaction.execute(
                "INSERT INTO agents (id, name) VALUES (?1, ?2)",
                (&id, name.as_str()),
            )?;
            transaction.execute(
                "INSERT INTO sessions
                     (agent_id, vendor, session_id, directory, started_at, last_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                (
                    &id,
                    request.session.vendor.as_str(),
                    request.session.id.as_str(),
                    &request.directory,
                    now,
                ),
            )?;
            Ok(Registered {
                name: name.to_string(),
                already: false,
            })
        })?;
        if registered.already {
            tracing::info!(name = registered.name, "already registered");
        } else {
            tracing::info!(agent = id, name = registered.name, "registered");
        }
        Ok(registered)
    }
}

/// When and where the Agent that holds a Name was last seen.
struct Holder {
    last_seen: i64,
    directory: String,
}

fn holder(transaction: &Transaction<'_>, name: &Name) -> rusqlite::Result<Option<Holder>> {
    transaction
        .query_row(
            "SELECT last_seen_at, directory FROM agents
             JOIN sessions ON sessions.agent_id = agents.id
             WHERE name = ?1 AND retired_at IS NULL
             ORDER BY last_seen_at DESC LIMIT 1",
            [name.as_str()],
            |row| {
                Ok(Holder {
                    last_seen: row.get(0)?,
                    directory: row.get(1)?,
                })
            },
        )
        .optional()
}

fn taken(name: &Name, holder: &Holder) -> Failure {
    Failure::refused(format!(
        "{name} is taken, last seen {} in {}. Choose another Name.",
        clock::local(holder.last_seen),
        printable(&holder.directory)
    ))
}

fn no_randomness(error: getrandom::Error) -> Failure {
    Failure::new(
        Word::StorageError,
        format!("the daemon could not make an identifier ({error}). Nothing was accepted."),
    )
}
