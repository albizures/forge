//! The database. Only the holder of the daemon's lock opens it, on one connection, and holds it
//! for the daemon's whole run. Schema 1 holds the Principals crew issued and its Starts; it never
//! holds a token, a prompt or a key.
mod checks;
mod migration;
mod open;
mod restore;

pub(crate) use open::SCHEMA;
pub(crate) use restore::{Restored, restore};

use rusqlite::Connection;
use std::sync::Mutex;

pub(crate) struct Store {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "held for the daemon's run; the Start commands use it"
        )
    )]
    connection: Mutex<Connection>,
}
