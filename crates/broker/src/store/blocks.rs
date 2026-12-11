//! The Principals whose Identity Tokens broker refuses, whatever Issuer signed them.
use super::{Abort, Store};
use crate::{clock, failure::Failure, wire::block::Blocked};
use forge_identity::Principal;
use rusqlite::{OptionalExtension, Row, Transaction};

impl Store {
    /// Blocks a Principal that is not Blocked yet. It need not have been seen.
    pub(crate) fn block(&self, principal: &Principal, now: i64) -> Result<Blocked, Failure> {
        let principal = principal.to_string();
        self.write(|transaction| {
            if let Some(blocked) = find(transaction, &principal)? {
                return Err(Failure::refused(format!(
                    "Principal {principal} is already Blocked, since {}.",
                    clock::local(blocked.blocked_at)
                ))
                .into());
            }
            transaction.execute(
                "INSERT INTO blocked_principals (principal, blocked_at) VALUES (?1, ?2)",
                (&principal, now),
            )?;
            Ok(Blocked {
                principal,
                blocked_at: now,
            })
        })
    }

    /// Lifts the block on a Principal that is Blocked.
    pub(crate) fn unblock(&self, principal: &Principal) -> Result<Blocked, Failure> {
        let principal = principal.to_string();
        self.write(|transaction| {
            let Some(blocked) = find(transaction, &principal)? else {
                return Err(
                    Failure::refused(format!("Principal {principal} is not Blocked.")).into(),
                );
            };
            transaction.execute(
                "DELETE FROM blocked_principals WHERE principal = ?1",
                [&principal],
            )?;
            Ok(blocked)
        })
    }

    /// The Blocked Principals, oldest block first.
    pub(crate) fn blocked(&self) -> Result<Vec<Blocked>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare(
                "SELECT principal, blocked_at FROM blocked_principals
                 ORDER BY blocked_at, principal",
            )?;
            let blocked = statement.query_map([], blocked)?;
            Ok(blocked.collect::<Result<_, _>>()?)
        })
    }
}

fn find(transaction: &Transaction<'_>, principal: &str) -> Result<Option<Blocked>, Abort> {
    Ok(transaction
        .query_row(
            "SELECT principal, blocked_at FROM blocked_principals WHERE principal = ?1",
            [principal],
            blocked,
        )
        .optional()?)
}

fn blocked(row: &Row<'_>) -> rusqlite::Result<Blocked> {
    Ok(Blocked {
        principal: row.get(0)?,
        blocked_at: row.get(1)?,
    })
}
