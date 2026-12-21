//! forge-records' own first migration, schema 1 to 2: one board, with Projects named by their id.
use super::{Step, Wrong};
#[cfg(test)]
use crate::database::open::Schema;
use rusqlite::Connection;
use std::fmt::Write;

pub(in crate::database) const TO_SCHEMA_2: Step = Step {
    check: no_slug_is_in_two_workspaces,
    sql: include_str!("to-schema-2.sql"),
    then: |_| Ok(()),
};

/// Refuses Projects that would become one, and names them all: whether they are the same Project
/// is for the Operator to say, whatever their Remote URLs.
fn no_slug_is_in_two_workspaces(connection: &Connection) -> Result<(), Wrong> {
    let mut projects = connection.prepare(
        "SELECT slug, workspace_id, remote_url FROM projects
         WHERE slug IN (SELECT slug FROM projects GROUP BY slug HAVING count(*) > 1)
         ORDER BY slug, workspace_id",
    )?;
    let mut rows = projects.query([])?;
    let mut clashes = String::new();
    let mut last = String::new();
    while let Some(row) = rows.next()? {
        let (slug, workspace): (String, String) = (row.get(0)?, row.get(1)?);
        if slug == last {
            clashes.push_str(" and");
        } else {
            let separator = if last.is_empty() { "" } else { "; " };
            write!(clashes, "{separator}{slug}")?;
        }
        match row.get::<_, Option<String>>(2)? {
            Some(url) => write!(
                clashes,
                " in {workspace} with Remote URL {:?}",
                without_credentials(&url)
            )?,
            None => write!(clashes, " in {workspace} with no Remote URL")?,
        }
        last = slug;
    }
    if clashes.is_empty() {
        return Ok(());
    }
    Err(format!(
        "a Slug becomes a Project Id, and these Slugs are each in several Workspaces: {clashes}"
    )
    .into())
}

/// A Remote URL fit for a message and the log (SEC-2): it is stored as typed, so its user
/// information may be a password or a token. The user of `git@host:path` is neither, and stays.
fn without_credentials(url: &str) -> String {
    let (scheme, rest) = match url.find("://") {
        Some(at) => url.split_at(at + "://".len()),
        None => ("", url),
    };
    let authority = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..authority].rfind('@') {
        Some(at) if !scheme.is_empty() || rest[..at].contains(':') => {
            format!("{scheme}{}", &rest[at + 1..])
        }
        _ => url.to_owned(),
    }
}

/// Schema 1 as release 0.1.0 made it, kept as it was.
#[cfg(test)]
pub(in crate::database) const SCHEMA_1: Schema = Schema {
    tables: &[
        include_str!("schema-1/workspaces.sql"),
        include_str!("schema-1/projects.sql"),
        include_str!("schema-1/records.sql"),
        include_str!("schema-1/notes.sql"),
        include_str!("schema-1/forced_completions.sql"),
    ],
    migrations: &[],
    seed: |_| Ok(()),
};

#[cfg(test)]
mod tests {
    use super::SCHEMA_1;
    use crate::database::open::{CURRENT, Schema, open_as};
    use rusqlite::Connection;
    use std::{path::Path, time::Duration};

    const BUSY: Duration = Duration::from_millis(100);

    /// Every table, index and trigger, without the comments, spacing and quotes that do not change
    /// what it is.
    fn schema(connection: &Connection) -> Vec<String> {
        connection
            .prepare("SELECT type, name, ifnull(sql, '') FROM sqlite_schema ORDER BY type, name")
            .unwrap()
            .query_map([], |row| {
                let sql: String = row.get(2)?;
                let words: Vec<&str> = sql
                    .lines()
                    .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
                    .flat_map(str::split_whitespace)
                    .collect();
                Ok(format!(
                    "{} {} {}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    words.join(" ").replace('"', "")
                ))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn open(path: &Path, as_schema: &Schema) -> Connection {
        open_as(path, BUSY, as_schema).unwrap()
    }

    #[test]
    fn a_migrated_database_has_the_schema_of_a_new_one() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let old = first.path().join("records.sqlite3");
        let new = second.path().join("records.sqlite3");
        drop(open(&old, &SCHEMA_1));
        let migrated = schema(&open(&old, &CURRENT));
        assert_eq!(migrated, schema(&open(&new, &CURRENT)));
        assert!(migrated.len() > 10, "{migrated:#?}");
        assert!(
            !migrated
                .iter()
                .any(|entry| entry.to_lowercase().contains("workspace")),
            "{migrated:#?}"
        );
    }
}
