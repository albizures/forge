//! Starts and the Principals they act as.
use super::Store;
use crate::{
    failure::{Failure, Word},
    ids::StartId,
    kind::{Kind, Terminal},
    paths::printable,
    wire::starts::{Caller, Place, Reserve, Settled, Start, State},
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use std::sync::{MutexGuard, PoisonError};

/// Every column a [`Start`] is read from, in the order [`read`] reads them.
const COLUMNS: &str = "number, label, kind, terminal, workshop, principal, caller, caller_session, \
    caller_unchecked_token, parent_principal, parent_start, working_folder, native_flags, \
    account_folder, state, reason, reserved_at, settled_at, ended_at, stopped_at, herdr_socket, \
    herdr_workspace, herdr_tab, herdr_pane, process_group, process_started, workshop_group, \
    workshop_started, workshop_program, project_folder";

/// How a Start is chosen: by its id, or by a Label.
pub(crate) enum Selector<'a> {
    Id(StartId),
    /// The latest Start with this Label.
    Latest(&'a str),
    /// The Running Start with this Label.
    Running(&'a str),
}

impl<'a> Selector<'a> {
    /// A Start id if the text is one, else a Label for its latest Start.
    pub(crate) fn parse(text: &'a str) -> Self {
        text.parse().map_or(Self::Latest(text), Self::Id)
    }

    /// A Start id if the text is one, else a Label for its Running Start.
    pub(crate) fn running(text: &'a str) -> Self {
        text.parse().map_or(Self::Running(text), Self::Id)
    }
}

impl Store {
    /// Reserves a Start, or finds the one reserved for this request key before. It acts as the
    /// Principal the request names, which must be one crew issued and no reserved or Running Start
    /// acts as, else as `new_principal`. Its Label must be held by no reserved or Running Start.
    pub(crate) fn reserve(
        &self,
        request: &Reserve,
        caller: &Caller,
        new_principal: &str,
        now: i64,
    ) -> Result<Start, Failure> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(storage)?;
        let found: Option<i64> = transaction
            .query_row(
                "SELECT number FROM starts WHERE request_key = ?1",
                [&request.request_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        let number = match found {
            Some(number) => number,
            None => reserve_new(&transaction, request, caller, new_principal, now)?,
        };
        let start = by_number(&transaction, number)?;
        transaction.commit().map_err(storage)?;
        Ok(start)
    }

    /// The reserved and Running Starts that hold a Label, or act as a Principal.
    pub(crate) fn holding(
        &self,
        label: &str,
        principal: Option<&str>,
    ) -> Result<Vec<Start>, Failure> {
        let connection = self.connection();
        let sql = format!(
            "SELECT {COLUMNS} FROM starts WHERE state IN ('reserved', 'started', 'uncertain') \
             AND (label = ?1 OR principal = ?2) ORDER BY number"
        );
        let mut statement = connection.prepare(&sql).map_err(storage)?;
        let rows = statement
            .query_map(params![label, principal], read)
            .map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }

    /// Records that a reserved Start was never settled within the launch deadline: it is
    /// uncertain. Any other Start is left as it is.
    pub(crate) fn lapse(&self, id: StartId, now: i64) -> Result<Start, Failure> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(storage)?;
        transaction
            .execute(
                "UPDATE starts SET state = 'uncertain', reason = ?2, settled_at = ?3
                 WHERE number = ?1 AND state = 'reserved'",
                params![id.0, NEVER_SETTLED, now],
            )
            .map_err(storage)?;
        let start = by_number(&transaction, id.0)?;
        transaction.commit().map_err(storage)?;
        Ok(start)
    }

    /// Records the parts of the Place handle given, while the Start is reserved.
    pub(crate) fn report_place(&self, id: StartId, place: &Place) -> Result<Start, Failure> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(storage)?;
        let start = by_number(&transaction, id.0)?;
        if start.state == State::Reserved {
            transaction
                .execute(
                    "UPDATE starts SET
                        herdr_socket = COALESCE(?2, herdr_socket),
                        herdr_workspace = COALESCE(?3, herdr_workspace),
                        herdr_tab = COALESCE(?4, herdr_tab),
                        herdr_pane = COALESCE(?5, herdr_pane),
                        process_group = COALESCE(?6, process_group),
                        process_started = COALESCE(?7, process_started),
                        workshop_group = COALESCE(?8, workshop_group),
                        workshop_started = COALESCE(?9, workshop_started),
                        workshop_program = COALESCE(?10, workshop_program),
                        project_folder = COALESCE(?11, project_folder)
                     WHERE number = ?1",
                    params![
                        id.0,
                        place.herdr_socket,
                        place.herdr_workspace,
                        place.herdr_tab,
                        place.herdr_pane,
                        place.process_group,
                        place.process_started,
                        place.workshop_group,
                        place.workshop_started,
                        place.workshop_program,
                        place.project_folder,
                    ],
                )
                .map_err(storage)?;
        }
        let start = by_number(&transaction, id.0)?;
        transaction.commit().map_err(storage)?;
        Ok(start)
    }

    /// Records what became of a launch, unless it is settled already. An uncertain Start, as one
    /// the CLI took too long to settle reads, becomes what the CLI reports: started, or failed
    /// with its reason.
    pub(crate) fn settle(
        &self,
        id: StartId,
        settled: Settled,
        reason: Option<&str>,
        now: i64,
    ) -> Result<Start, Failure> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(storage)?;
        let start = by_number(&transaction, id.0)?;
        let state = match (start.state, settled) {
            (State::Reserved | State::Uncertain, Settled::Started) => Some(State::Started),
            (State::Reserved | State::Uncertain, Settled::Failed) => Some(State::Failed),
            (State::Reserved, Settled::Uncertain) => Some(State::Uncertain),
            _ => None,
        };
        if let Some(state) = state {
            transaction
                .execute(
                    "UPDATE starts SET state = ?2, reason = ?3, settled_at = ?4 WHERE number = ?1",
                    params![id.0, state.name(), reason, now],
                )
                .map_err(storage)?;
        }
        let start = by_number(&transaction, id.0)?;
        transaction.commit().map_err(storage)?;
        Ok(start)
    }

    /// Records that a Start's Agent was observed gone, without a Stop: a Running Start is Ended.
    /// Any other Start is left as it is.
    pub(crate) fn ended(&self, id: StartId, now: i64) -> Result<Start, Failure> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(storage)?;
        let start = by_number(&transaction, id.0)?;
        if start.state.is_running() {
            transaction
                .execute(
                    "UPDATE starts SET state = 'ended', ended_at = ?2 WHERE number = ?1",
                    params![id.0, now],
                )
                .map_err(storage)?;
        }
        let start = by_number(&transaction, id.0)?;
        transaction.commit().map_err(storage)?;
        Ok(start)
    }

    /// Records that a Running Start's Agent was stopped. Any other Start is left as it is.
    pub(crate) fn stopped(&self, id: StartId, now: i64) -> Result<Start, Failure> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(storage)?;
        let start = by_number(&transaction, id.0)?;
        if start.state.is_running() {
            transaction
                .execute(
                    "UPDATE starts SET state = 'stopped', stopped_at = ?2 WHERE number = ?1",
                    params![id.0, now],
                )
                .map_err(storage)?;
        }
        let start = by_number(&transaction, id.0)?;
        transaction.commit().map_err(storage)?;
        Ok(start)
    }

    /// The Start a selector names.
    pub(crate) fn find(&self, selector: &Selector<'_>) -> Result<Start, Failure> {
        let connection = self.connection();
        match selector {
            Selector::Id(id) => by_number(&connection, id.0),
            Selector::Latest(label) => {
                let sql = format!(
                    "SELECT {COLUMNS} FROM starts WHERE label = ?1 ORDER BY number DESC LIMIT 1"
                );
                connection
                    .query_row(&sql, [label], read)
                    .optional()
                    .map_err(storage)?
                    .ok_or_else(|| {
                        Failure::new(
                            Word::UnknownStart,
                            format!("no Start has the Label {label}."),
                        )
                        .hint("forge-crew agents --all")
                    })
            }
            Selector::Running(label) => {
                let sql = format!(
                    "SELECT {COLUMNS} FROM starts WHERE label = ?1 \
                     AND state IN ('started', 'uncertain') ORDER BY number DESC LIMIT 1"
                );
                connection
                    .query_row(&sql, [label], read)
                    .optional()
                    .map_err(storage)?
                    .ok_or_else(|| {
                        Failure::new(
                            Word::UnknownStart,
                            format!("no Running Agent has the Label {label}."),
                        )
                        .hint("forge-crew agents")
                    })
            }
        }
    }

    /// The reserved and Running Starts, or every Start, oldest first.
    pub(crate) fn list(&self, all: bool) -> Result<Vec<Start>, Failure> {
        let connection = self.connection();
        let sql = format!(
            "SELECT {COLUMNS} FROM starts WHERE ?1 OR state IN ('reserved', 'started', 'uncertain') \
             ORDER BY number"
        );
        let mut statement = connection.prepare(&sql).map_err(storage)?;
        let rows = statement.query_map([all], read).map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        // A panic inside a transaction drops it, which rolls it back.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Why a Start reserved and never settled reads as uncertain.
const NEVER_SETTLED: &str = "the CLI never said what became of it";

/// Adds a Start for a request not seen before, once its Label and any `--as` Principal are free.
fn reserve_new(
    transaction: &Transaction<'_>,
    request: &Reserve,
    caller: &Caller,
    new_principal: &str,
    now: i64,
) -> Result<i64, Failure> {
    if let Some(holder) = holder(transaction, "label", &request.label)? {
        return Err(Failure::new(
            Word::LabelTaken,
            format!(
                "the Label {} names {}, which is {}. Choose another Label, or stop {} first.",
                printable(&request.label),
                holder.id,
                holder.state.name(),
                holder.id
            ),
        )
        .hint(format!("forge-crew show {}", holder.id)));
    }
    let principal = match &request.principal {
        Some(principal) => {
            reissued(transaction, principal)?;
            Principal::Issued(principal)
        }
        None => Principal::New(new_principal),
    };
    let caller = parent_known(transaction, caller)?;
    insert(transaction, request, &caller, principal, now).map_err(storage)
}

/// The reserved or Running Start whose column holds this value, if any.
fn holder(
    transaction: &Transaction<'_>,
    column: &str,
    value: &str,
) -> Result<Option<Start>, Failure> {
    let sql = format!(
        "SELECT {COLUMNS} FROM starts WHERE {column} = ?1 \
         AND state IN ('reserved', 'started', 'uncertain') ORDER BY number LIMIT 1"
    );
    transaction
        .query_row(&sql, [value], read)
        .optional()
        .map_err(storage)
}

/// Refuses a Principal for `--as` that crew never issued, or that a reserved or Running Start
/// acts as.
fn reissued(transaction: &Transaction<'_>, principal: &str) -> Result<(), Failure> {
    let issued: bool = transaction
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM principals WHERE principal = ?1)",
            [principal],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !issued {
        return Err(Failure::new(
            Word::PrincipalRefused,
            format!(
                "crew never issued the Principal {}, so it cannot start an Agent as it.",
                printable(principal)
            ),
        )
        .hint("forge-crew agents --all"));
    }
    if let Some(holder) = holder(transaction, "principal", principal)? {
        return Err(Failure::new(
            Word::PrincipalRefused,
            format!(
                "the Principal {principal} acts in {}, which is {}: two Agents never act as one \
                 Principal.",
                holder.id,
                holder.state.name()
            ),
        )
        .hint(format!("forge-crew show {}", holder.id)));
    }
    Ok(())
}

/// The Caller, unless it names a Parent Start this store does not hold, as after a restore: then
/// a host agent with a token crew could not place.
fn parent_known(transaction: &Transaction<'_>, caller: &Caller) -> Result<Caller, Failure> {
    if let Caller::Agent { parent_start, .. } = caller {
        let number = parent_start.parse::<StartId>().ok().map(|id| id.0);
        let known: bool = transaction
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM starts WHERE number = ?1)",
                [number],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !known {
            return Ok(Caller::HostAgent {
                session: None,
                unchecked_token: true,
            });
        }
    }
    Ok(caller.clone())
}

/// The Principal a new Start acts as.
#[derive(Clone, Copy)]
enum Principal<'a> {
    /// Made for it.
    New(&'a str),
    /// Issued before, for `--as`.
    Issued(&'a str),
}

/// Adds the Start, and its Principal when it is a new one, and returns the Start's number.
fn insert(
    transaction: &Transaction<'_>,
    request: &Reserve,
    caller: &Caller,
    principal: Principal<'_>,
    now: i64,
) -> rusqlite::Result<i64> {
    let principal = match principal {
        Principal::New(principal) => {
            transaction.execute(
                "INSERT INTO principals (principal, issued) VALUES (?1, ?2)",
                params![principal, now],
            )?;
            principal
        }
        Principal::Issued(principal) => principal,
    };
    let number: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(number), 0) + 1 FROM starts",
        [],
        |row| row.get(0),
    )?;
    let (caller, session, unchecked, parent_principal, parent_start) = match caller {
        Caller::Operator => ("operator", None, false, None, None),
        Caller::HostAgent {
            session,
            unchecked_token,
        } => ("host-agent", session.clone(), *unchecked_token, None, None),
        Caller::Agent {
            parent_principal,
            parent_start,
        } => (
            "agent",
            None,
            false,
            Some(parent_principal.clone()),
            parent_start.parse::<StartId>().ok().map(|id| id.0),
        ),
    };
    let flags = serde_json::to_string(&request.native_flags)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    transaction.execute(
        "INSERT INTO starts (number, request_key, principal, kind, label, terminal, workshop,
            working_folder, native_flags, account_folder, caller, caller_session,
            caller_unchecked_token, parent_principal, parent_start, state, reserved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 'reserved', ?16)",
        params![
            number,
            request.request_key,
            principal,
            request.kind.name(),
            request.label,
            request.terminal.name(),
            request.workshop,
            request.working_folder,
            flags,
            request.account_folder,
            caller,
            session,
            unchecked,
            parent_principal,
            parent_start,
            now,
        ],
    )?;
    Ok(number)
}

fn by_number(connection: &Connection, number: i64) -> Result<Start, Failure> {
    let sql = format!("SELECT {COLUMNS} FROM starts WHERE number = ?1");
    connection
        .query_row(&sql, [number], read)
        .optional()
        .map_err(storage)?
        .ok_or_else(|| {
            Failure::new(
                Word::UnknownStart,
                format!("no Start is {}.", StartId(number)),
            )
            .hint("forge-crew agents --all")
        })
}

fn read(row: &Row<'_>) -> rusqlite::Result<Start> {
    let caller = match row.get_ref(6)?.as_str()? {
        "operator" => Caller::Operator,
        "host-agent" => Caller::HostAgent {
            session: row.get(7)?,
            unchecked_token: row.get(8)?,
        },
        _ => Caller::Agent {
            parent_principal: row.get(9)?,
            parent_start: StartId(row.get(10)?).to_string(),
        },
    };
    let flags: String = row.get(12)?;
    Ok(Start {
        id: StartId(row.get(0)?).to_string(),
        label: row.get(1)?,
        kind: parsed(row, 2, Kind::named)?,
        terminal: parsed(row, 3, Terminal::named)?,
        workshop: row.get(4)?,
        principal: row.get(5)?,
        caller,
        working_folder: row.get(11)?,
        native_flags: serde_json::from_str(&flags).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                12,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        account_folder: row.get(13)?,
        state: parsed(row, 14, State::named)?,
        reason: row.get(15)?,
        reserved_at: row.get(16)?,
        settled_at: row.get(17)?,
        ended_at: row.get(18)?,
        stopped_at: row.get(19)?,
        place: Place {
            herdr_socket: row.get(20)?,
            herdr_workspace: row.get(21)?,
            herdr_tab: row.get(22)?,
            herdr_pane: row.get(23)?,
            process_group: row.get(24)?,
            process_started: row.get(25)?,
            workshop_group: row.get(26)?,
            workshop_started: row.get(27)?,
            workshop_program: row.get(28)?,
            project_folder: row.get(29)?,
        },
    })
}

/// A stored name, which the schema's checks keep to the known ones.
fn parsed<T>(row: &Row<'_>, column: usize, named: fn(&str) -> Option<T>) -> rusqlite::Result<T> {
    let text = row.get_ref(column)?.as_str()?;
    named(text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            format!("{text} is no known value").into(),
        )
    })
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "taken by value to serve as a map_err function"
)]
fn storage(error: rusqlite::Error) -> Failure {
    tracing::error!(%error, "the database failed");
    Failure::new(
        Word::StorageError,
        format!("the daemon could not use its database ({error})."),
    )
}
