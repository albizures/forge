//! What became of registrations, for attempts that come again.
use super::{
    Abort, Store,
    agents::{parsed, unknown_value},
    registration::Accepted,
};
use crate::{
    failure::Failure,
    identity::Session,
    wire::register::{Change, Previous, Register, Registered, Running, Wanted},
};
use rusqlite::{OptionalExtension, Row, Transaction};

/// Finds what was answered to this registration. One with other content is refused.
pub(super) fn find(
    transaction: &Transaction<'_>,
    request: &Register,
    session: &Session,
) -> Result<Option<Registered>, Abort> {
    let (wanted, name) = wanted(&request.wanted);
    let found = transaction
        .query_row(
            "SELECT registrations.vendor = ?2 AND registrations.session_id = ?3
                 AND registrations.directory = ?4 AND wanted = ?5 AND wanted_name IS ?6,
                 name, left_name, change, sessions.session_id, last_seen_at, previous_running
             FROM registrations LEFT JOIN sessions ON sessions.id = previous
             WHERE registrations.id = ?1",
            (
                &request.id,
                session.vendor.as_str(),
                session.id.as_str(),
                &request.directory,
                wanted,
                name,
            ),
            |row| {
                let same: bool = row.get(0)?;
                same.then(|| registered(row)).transpose()
            },
        )
        .optional()?;
    match found {
        Some(None) => {
            Err(Failure::refused("this registration is already stored with other content.").into())
        }
        Some(Some(registered)) => Ok(Some(registered)),
        None => Ok(None),
    }
}

fn registered(row: &Row<'_>) -> rusqlite::Result<Registered> {
    let previous = match row.get(4)? {
        Some(session) => Some(Previous {
            session,
            last_seen: row.get(5)?,
            running: parsed(row, 6, Running::parse)?,
        }),
        None => None,
    };
    let change: String = row.get(3)?;
    Ok(Registered {
        name: row.get(1)?,
        left: row.get(2)?,
        change: match change.as_str() {
            "already" => Change::Already,
            "new" => Change::New,
            "continued" => Change::Continued(previous),
            "replaced" => Change::Replaced(previous),
            _ => return Err(unknown_value(3, &change)),
        },
    })
}

/// Records what is answered to a registration.
pub(super) fn insert(
    transaction: &Transaction<'_>,
    request: &Register,
    session: &Session,
    accepted: &Accepted,
) -> rusqlite::Result<()> {
    let Accepted { registered, past } = accepted;
    let (wanted, wanted_name) = wanted(&request.wanted);
    let change = match registered.change {
        Change::Already => "already",
        Change::New => "new",
        Change::Continued(_) => "continued",
        Change::Replaced(_) => "replaced",
    };
    let running = registered
        .change
        .previous()
        .map(|lost| lost.running.as_str());
    transaction.execute(
        "INSERT INTO registrations (id, vendor, session_id, directory, wanted, wanted_name,
             name, change, left_name, previous, previous_running)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        (
            &request.id,
            session.vendor.as_str(),
            session.id.as_str(),
            &request.directory,
            wanted,
            wanted_name,
            &registered.name,
            change,
            &registered.left,
            past,
            running,
        ),
    )?;
    Ok(())
}

fn wanted(wanted: &Wanted) -> (&'static str, Option<&str>) {
    match wanted {
        Wanted::New(name) => ("new", name.as_deref()),
        Wanted::Continue(name) => ("continue", Some(name)),
        Wanted::Replace(name) => ("replace", Some(name)),
    }
}

impl Store {
    /// Records whether the Session that lost its Name in a registration appears to run, as its
    /// caller is about to be told.
    pub(crate) fn appears(&self, registration: &str, running: Running) -> Result<(), Failure> {
        self.write(|transaction| {
            transaction.execute(
                "UPDATE registrations SET previous_running = ?2 WHERE id = ?1",
                (registration, running.as_str()),
            )?;
            Ok(())
        })
    }
}
