//! The Issuers whose Identity Tokens broker accepts.
use super::{Abort, Store};
use crate::{failure::Failure, wire::trust::Issuer};
use forge_identity::{Principal, PublicKey};
use rusqlite::{OptionalExtension, Row, Transaction};

impl Store {
    /// Trusts an Issuer that is not trusted yet, under a nickname that is free.
    pub(crate) fn trust(
        &self,
        key: &PublicKey,
        nickname: Option<&str>,
        now: i64,
    ) -> Result<Issuer, Failure> {
        let (key, key_id) = (key.to_string(), key.key_id().to_string());
        self.write(|transaction| {
            if let Some(trusted) = find(transaction, "key = ?1", &key)? {
                let as_nickname = trusted
                    .nickname
                    .map_or_else(String::new, |nickname| format!(", as {nickname}"));
                return Err(Failure::refused(format!(
                    "Issuer {} is already trusted{as_nickname}.",
                    trusted.key_id
                ))
                .into());
            }
            if let Some(nickname) = nickname
                && let Some(holder) = find(transaction, "nickname = ?1", nickname)?
            {
                return Err(Failure::refused(format!(
                    "the nickname {nickname} is taken by Issuer {}.",
                    holder.key_id
                ))
                .into());
            }
            transaction.execute(
                "INSERT INTO issuers (key, key_id, nickname, added_at) VALUES (?1, ?2, ?3, ?4)",
                (&key, &key_id, nickname, now),
            )?;
            Ok(Issuer {
                key_id,
                nickname: nickname.map(str::to_owned),
                added_at: now,
            })
        })
    }

    /// Stops trusting the Issuer with this key (as [`crate::issuers::stored_form`] gives it), key
    /// id or nickname. While the Restricted Socket is on, the last one stays.
    pub(crate) fn distrust(&self, named: &str, restricted: bool) -> Result<Issuer, Failure> {
        self.write(|transaction| {
            let condition = "key = ?1 OR key_id = ?1 OR nickname = ?1";
            let Some(issuer) = find(transaction, condition, named)? else {
                return Err(Failure::refused(format!(
                    "no trusted Issuer has the key or nickname {}.",
                    crate::paths::printable(named)
                ))
                .into());
            };
            let trusted: i64 =
                transaction.query_row("SELECT count(*) FROM issuers", [], |row| row.get(0))?;
            if restricted && trusted == 1 {
                return Err(Failure::refused(format!(
                    "Issuer {} is the last one trusted, and the Restricted Socket is on, so no token could be accepted on it.",
                    issuer.key_id
                ))
                .next("trust another Issuer first, or turn the Restricted Socket off in config.toml and restart the daemon.")
                .into());
            }
            transaction.execute("DELETE FROM issuers WHERE key_id = ?1", [&issuer.key_id])?;
            Ok(issuer)
        })
    }

    /// The trusted Issuers, oldest first.
    pub(crate) fn issuers(&self) -> Result<Vec<Issuer>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare(
                "SELECT key_id, nickname, added_at FROM issuers ORDER BY added_at, key_id",
            )?;
            let issuers = statement.query_map([], issuer)?;
            Ok(issuers.collect::<Result<_, _>>()?)
        })
    }
}

impl Store {
    /// The keys of the trusted Issuers, against which tokens are checked.
    pub(crate) fn trusted_keys(&self) -> Result<Vec<PublicKey>, Failure> {
        self.read(|transaction| {
            let mut statement = transaction.prepare("SELECT key FROM issuers")?;
            let keys = statement.query_map([], |row| row.get::<_, String>(0))?;
            keys.map(|key| {
                let key = key?;
                key.parse().map_err(|_| {
                    Abort::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        "a stored Issuer's key is no k4.public".into(),
                    ))
                })
            })
            .collect()
        })
    }

    /// Whether a token naming this Principal may be served.
    pub(crate) fn standing(&self, principal: &Principal) -> Result<Standing, Failure> {
        self.read(|transaction| {
            let principal = principal.to_string();
            let blocked: bool = transaction.query_row(
                "SELECT EXISTS (SELECT 1 FROM blocked_principals WHERE principal = ?1)",
                [&principal],
                |row| row.get(0),
            )?;
            if blocked {
                return Ok(Standing::Blocked);
            }
            let retired = transaction
                .query_row(
                    "SELECT name, retired_at FROM participants
                     WHERE principal = ?1 AND retired_at IS NOT NULL",
                    [&principal],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            Ok(match retired {
                Some((name, at)) => Standing::Retired { name, at },
                None => Standing::Usable,
            })
        })
    }
}

/// What may become of a token naming a Principal, whatever else it asks.
pub(crate) enum Standing {
    /// Neither Blocked nor bound to a Retired Participant.
    Usable,
    Blocked,
    /// Bound to this Participant, Retired at this time.
    Retired {
        name: String,
        at: i64,
    },
}

fn find(
    transaction: &Transaction<'_>,
    condition: &str,
    value: &str,
) -> Result<Option<Issuer>, Abort> {
    let sql = format!("SELECT key_id, nickname, added_at FROM issuers WHERE {condition}");
    Ok(transaction.query_row(&sql, [value], issuer).optional()?)
}

fn issuer(row: &Row<'_>) -> rusqlite::Result<Issuer> {
    Ok(Issuer {
        key_id: row.get(0)?,
        nickname: row.get(1)?,
        added_at: row.get(2)?,
    })
}
