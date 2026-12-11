//! Retiring the Participant that holds a Name, as the Operator asks.
use super::{Store, registration};
use crate::{clock, failure::Failure, name::Name, wire::retire::RetiredParticipant};
use rusqlite::OptionalExtension;

impl Store {
    /// Retires the Participant holding a Name, as `register --replace` does, and leaves the Name free.
    /// A Name that nobody holds is refused.
    pub(crate) fn retire(&self, name: &Name, now: i64) -> Result<RetiredParticipant, Failure> {
        self.write(|transaction| {
            let held: bool = transaction.query_row(
                "SELECT EXISTS (SELECT 1 FROM participants
                     WHERE name = ?1 AND retired_at IS NULL)",
                [name.as_str()],
                |row| row.get(0),
            )?;
            if !held {
                let last: Option<i64> = transaction
                    .query_row(
                        "SELECT max(retired_at) FROM participants WHERE name = ?1",
                        [name.as_str()],
                        |row| row.get(0),
                    )
                    .optional()?
                    .flatten();
                return Err(free(name, last).into());
            }
            let participant = registration::holding(transaction, name, |name| free(name, None))?;
            registration::retire(transaction, &participant, now)?;
            Ok(RetiredParticipant {
                name: name.to_string(),
                retired_at: now,
            })
        })
    }
}

fn free(name: &Name, retired: Option<i64>) -> Failure {
    Failure::refused(match retired {
        Some(at) => format!(
            "{name} was Retired at {}, and the Name is free.",
            clock::local(at)
        ),
        None => format!("nobody is called {name}, and the Name is free."),
    })
}
