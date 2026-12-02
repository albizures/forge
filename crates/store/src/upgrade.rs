//! Explicit offline upgrades. Ordinary repository opening never migrates a store.
//!
//! Schema 20 is the oldest source and is frozen in `upgrade/schema20.sql`. The one
//! step, 20 to 21, lives in `upgrade/v020_to_v021.rs`; a schema 21 source transfers
//! as it is.

#[cfg(test)]
#[path = "upgrade_tests.rs"]
mod tests;
use std::{fs, path::Path};

use forge_app::{
    RegistrationError,
    storage_upgrade::{
        StoreInspection, TableInventory, UPGRADE_INTERFACE_VERSION, UpgradeCapabilities,
    },
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, types::ValueRef};
use sha2::{Digest, Sha256};

use super::storage_error;

mod v020_to_v021;

const APPLICATION_ID: i64 = 0x464f_5247;
const TARGET_SCHEMA: u32 = 21;
/// The retained revision that upgrades stores older than schema 20.
const STOP_REVISION: &str = "56cd147";

fn error(message: impl Into<String>) -> RegistrationError {
    RegistrationError::new("state-upgrade-blocked", message)
}

#[must_use]
pub fn capabilities() -> UpgradeCapabilities {
    UpgradeCapabilities {
        interface_version: UPGRADE_INTERFACE_VERSION,
        target_schema: TARGET_SCHEMA,
        supported_sources: vec![20, TARGET_SCHEMA],
        waits_for_decisions: false,
    }
}

/// Inspect a store without initialization, checkpointing, or marker writes.
///
/// # Errors
/// Rejects corrupt, unknown, structurally incompatible, or newer stores.
pub fn inspect(path: &Path) -> Result<StoreInspection, RegistrationError> {
    if fs::metadata(path).map_err(|e| error(e.to_string()))?.len() == 0 {
        return Ok(StoreInspection {
            schema: None,
            fingerprint: format!("{:x}", Sha256::digest([])),
            pristine: true,
            blockers: vec![],
            tables: vec![],
        });
    }
    let connection = read_only(path)?;
    let transaction = connection.unchecked_transaction().map_err(storage_error)?;
    inspection(&transaction)
}

fn read_only(path: &Path) -> Result<Connection, RegistrationError> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(storage_error)
}

fn inventory(c: &Connection) -> Result<Vec<TableInventory>, RegistrationError> {
    let mut statement = c.prepare("SELECT name, sql FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").map_err(storage_error)?;
    let tables = statement
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(storage_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_error)?;
    tables
        .into_iter()
        .map(|(name, definition)| {
            let quoted = name.replace('"', "\"\"");
            let mut query = c
                .prepare(&format!("SELECT * FROM \"{quoted}\""))
                .map_err(storage_error)?;
            let columns = query.column_count();
            let mut rows = query.query([]).map_err(storage_error)?;
            let mut hashes = Vec::new();
            while let Some(row) = rows.next().map_err(storage_error)? {
                let mut hash = Sha256::new();
                for column in 0..columns {
                    match row.get_ref(column).map_err(storage_error)? {
                        ValueRef::Null => hash.update([0]),
                        ValueRef::Integer(v) => {
                            hash.update([1]);
                            hash.update(v.to_le_bytes());
                        }
                        ValueRef::Real(v) => {
                            hash.update([2]);
                            hash.update(v.to_bits().to_le_bytes());
                        }
                        ValueRef::Text(v) | ValueRef::Blob(v) => {
                            hash.update([
                                if matches!(
                                    row.get_ref(column).map_err(storage_error)?,
                                    ValueRef::Text(_)
                                ) {
                                    3
                                } else {
                                    4
                                },
                            ]);
                            hash.update((v.len() as u64).to_le_bytes());
                            hash.update(v);
                        }
                    }
                }
                hashes.push(hash.finalize());
            }
            hashes.sort();
            let count = hashes.len() as u64;
            let mut hash = Sha256::new();
            for row in hashes {
                hash.update(row);
            }
            Ok(TableInventory {
                name,
                definition,
                rows: count,
                digest: format!("{:x}", hash.finalize()),
            })
        })
        .collect()
}

fn check_integrity(c: &Connection) -> Result<(), RegistrationError> {
    let integrity: String = c
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(storage_error)?;
    if integrity != "ok" {
        return Err(error(format!("SQLite integrity check failed: {integrity}")));
    }
    Ok(())
}

fn check_foreign_keys(c: &Connection) -> Result<(), RegistrationError> {
    let broken: Option<(String, i64, String)> = c
        .query_row("PRAGMA foreign_key_check", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(storage_error)?;
    if let Some((table, row, parent)) = broken {
        return Err(error(format!(
            "foreign key validation failed: {table} row {row} has no {parent}"
        )));
    }
    Ok(())
}

/// The frozen schema 20 contract, or schema 21 as the step leaves it.
fn reference(schema: u32) -> Result<Connection, RegistrationError> {
    let c = Connection::open_in_memory().map_err(storage_error)?;
    c.execute_batch(include_str!("upgrade/schema20.sql"))
        .map_err(storage_error)?;
    match schema {
        20 => {}
        TARGET_SCHEMA => c.execute_batch(v020_to_v021::SQL).map_err(storage_error)?,
        _ => return Err(error("missing frozen schema contract")),
    }
    c.pragma_update(None, "user_version", schema)
        .map_err(storage_error)?;
    Ok(c)
}

/// Every Record, and the Updates, Checks and Findings read with it, must decode with
/// this version. The error names the row.
fn decode_records(c: &Connection) -> Result<(), RegistrationError> {
    let named = |row: String| {
        move |e: RegistrationError| {
            error(format!(
                "{row} cannot be read by this version: {}",
                e.message
            ))
        }
    };
    for id in ids(c, "SELECT id FROM records ORDER BY id", [])? {
        let record = format!("Record {id}");
        // Stacks decode with the Record while they exist (ticket 05 removes them).
        super::load_record(c, id)
            .and_then(|_| super::stacks::load(c, id))
            .map_err(named(record.clone()))?;
        for update in ids(
            c,
            "SELECT id FROM record_updates WHERE record_id = ?1 ORDER BY id",
            [id.cast_signed()],
        )? {
            c.query_row(
                "SELECT id, created_at_millis, kind, from_status, to_status, related_record_id, comment_id, relationship_kind, assessment_id, finding_activity_id, from_mode, to_mode, mode_actor, mode_message FROM record_updates WHERE id = ?1",
                [update.cast_signed()],
                super::update_from_row,
            )
            .map_err(storage_error)
            .map_err(named(format!("{record} Update {update}")))?;
        }
        for check in ids(
            c,
            "SELECT id FROM record_checks WHERE record_id = ?1 ORDER BY id",
            [id.cast_signed()],
        )? {
            let row = format!("{record} Check {check}");
            super::checks::load(c, id, check).map_err(named(row.clone()))?;
            c.prepare(&format!(
                "SELECT {} FROM check_assessments WHERE check_id = ?1 ORDER BY id",
                super::checks::ASSESSMENT_COLUMNS
            ))
            .and_then(|mut assessments| {
                assessments
                    .query_map([check.cast_signed()], super::checks::assessment)?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(storage_error)
            .map_err(named(row))?;
        }
        for finding in ids(
            c,
            "SELECT id FROM record_findings WHERE record_id = ?1 ORDER BY id",
            [id.cast_signed()],
        )? {
            let row = format!("{record} Finding {finding}");
            super::findings::load(c, id, finding, None).map_err(named(row.clone()))?;
            c.prepare(&format!(
                "SELECT {} FROM finding_activities WHERE finding_id = ?1 ORDER BY id",
                super::findings::ACTIVITY_COLUMNS
            ))
            .and_then(|mut activities| {
                activities
                    .query_map([finding.cast_signed()], super::findings::activity)?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(storage_error)
            .map_err(named(row))?;
        }
    }
    Ok(())
}

fn ids(
    c: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<u64>, RegistrationError> {
    c.prepare(sql)
        .map_err(storage_error)?
        .query_map(params, |r| r.get::<_, i64>(0))
        .map_err(storage_error)?
        .map(|id| id.map(i64::cast_unsigned).map_err(storage_error))
        .collect()
}

fn inspection(c: &Connection) -> Result<StoreInspection, RegistrationError> {
    let application: i64 = c
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(storage_error)?;
    let schema: u32 = c
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(storage_error)?;
    if application == APPLICATION_ID && schema < 20 {
        return Err(error(format!(
            "schema {schema} is older than schema 20, the oldest source this version upgrades; upgrade it to schema 20 with Forge's Stop revision ({STOP_REVISION}) first"
        )));
    }
    if application != APPLICATION_ID || !capabilities().supported_sources.contains(&schema) {
        return Err(error(
            "unsupported application or schema; supported source schemas: 20, 21",
        ));
    }
    check_integrity(c)?;
    check_foreign_keys(c)?;
    let tables = inventory(c)?;
    let expected = reference(schema)?;
    let reference = inventory(&expected)?;
    let definitions = |items: &[TableInventory]| {
        items
            .iter()
            .map(|t| (t.name.clone(), t.definition.clone()))
            .collect::<Vec<_>>()
    };
    if definitions(&tables) != definitions(&reference) {
        return Err(error(
            "store table definitions do not match the advertised schema",
        ));
    }
    // Indexes and triggers are also part of the storage contract. Unknown ones
    // could change migration semantics and must not be silently accepted.
    if objects(c)? != objects(&expected)? {
        return Err(error("unexpected indexes, views, or triggers"));
    }
    let blockers = if schema == 20 {
        v020_to_v021::blockers(c, super::now_millis()?)?
    } else {
        decode_records(c)?;
        vec![]
    };
    let mut hash = Sha256::new();
    hash.update(schema.to_le_bytes());
    for t in &tables {
        hash.update(serde_json::to_vec(t).map_err(|e| error(e.to_string()))?);
    }
    for object in objects(c)? {
        hash.update(serde_json::to_vec(&object).map_err(|e| error(e.to_string()))?);
    }
    Ok(StoreInspection {
        schema: Some(schema),
        fingerprint: format!("{:x}", hash.finalize()),
        pristine: tables == reference,
        blockers,
        tables,
    })
}

fn objects(c: &Connection) -> Result<Vec<(String, String)>, RegistrationError> {
    c.prepare("SELECT name, sql FROM sqlite_schema WHERE type != 'table' AND sql IS NOT NULL ORDER BY name").map_err(storage_error)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(storage_error)?
        .collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

/// Make a consistent, standalone SQLite snapshot, including committed WAL data.
/// Caller must hold the daemon sidecar ownership lock for the source.
///
/// # Errors
/// Refuses an existing output or a source with unresolved execution ownership.
pub fn snapshot(source: &Path, output: &Path) -> Result<StoreInspection, RegistrationError> {
    let c = read_only(source)?;
    let before = inspection(&c)?;
    if !before.blockers.is_empty() {
        return Err(error(before.blockers.join("; ")));
    }
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| error(e.to_string()))?;
    drop(file);
    // Reserve output, but never expose a partially written SQLite snapshot as
    // a complete artifact. A surviving worker after manager death writes only
    // this request's private working file; abandoned attempts never reuse it.
    let name = output
        .file_name()
        .ok_or_else(|| error("snapshot output needs a file name"))?;
    let working = output.with_file_name(format!("{}.working", name.to_string_lossy()));
    drop(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&working)
            .map_err(|e| error(e.to_string()))?,
    );
    c.backup(rusqlite::MAIN_DB, &working, None)
        .map_err(storage_error)?;
    // Produce a standalone artifact regardless of the source's WAL mode.
    let copy = Connection::open_with_flags(&working, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(storage_error)?;
    copy.pragma_update(None, "journal_mode", "DELETE")
        .map_err(storage_error)?;
    drop(copy);
    let after = inspect(&working)?;
    if before != after {
        return Err(error("source changed during snapshot"));
    }
    fs::File::open(&working)
        .and_then(|f| f.sync_all())
        .map_err(|e| error(e.to_string()))?;
    fs::rename(&working, output).map_err(|e| error(e.to_string()))?;
    Ok(after)
}

/// Upgrade only an explicit staging copy; never called during ordinary opening.
///
/// # Errors
/// Rolls back the whole step on a refusal, a failed check or an SQL failure.
pub fn migrate(path: &Path) -> Result<StoreInspection, RegistrationError> {
    migrate_with_decisions(path, &[])
}

/// Kept for the management interface. This target takes no decisions.
///
/// # Errors
/// Refuses any decision, then behaves like [`migrate`].
pub fn migrate_with_decisions(
    path: &Path,
    decisions: &[forge_app::storage_upgrade::WaitsForDecision],
) -> Result<StoreInspection, RegistrationError> {
    if !decisions.is_empty() {
        return Err(error(format!(
            "schema {TARGET_SCHEMA} takes no Waits-For decisions"
        )));
    }
    let mut c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(storage_error)?;
    c.pragma_update(None, "journal_mode", "DELETE")
        .map_err(storage_error)?;
    migrate_connection(&mut c, |_| Ok(()))
}

/// The step in one exclusive transaction. `after_apply` runs between the step and
/// its checks; tests use it to force each check to fail.
fn migrate_connection(
    c: &mut Connection,
    after_apply: impl FnOnce(&Connection) -> Result<(), RegistrationError>,
) -> Result<StoreInspection, RegistrationError> {
    c.pragma_update(None, "foreign_keys", true)
        .map_err(storage_error)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Exclusive)
        .map_err(storage_error)?;
    let before = inspection(&tx)?;
    if !before.blockers.is_empty() {
        return Err(error(before.blockers.join("; ")));
    }
    match before.schema {
        Some(20) => {
            v020_to_v021::apply(&tx)?;
            after_apply(&tx)?;
            v020_to_v021::verify(&tx, &before.tables)?;
        }
        Some(TARGET_SCHEMA) => {}
        _ => return Err(error("unsupported migration source")),
    }
    // Inspecting as schema 21 proves the schema matches and every Record decodes.
    let after = inspection(&tx)?;
    tx.commit().map_err(storage_error)?;
    Ok(after)
}
