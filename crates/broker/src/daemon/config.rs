//! The daemon's optional `config.toml`, read once at start. A missing file means the defaults.
use crate::{failure::Failure, paths::printable};
use std::{fs, io::ErrorKind, path::Path};
use toml_edit::{Item, TableLike};

pub(crate) const CONFIG: &str = "config.toml";

/// What the Operator chose in `config.toml`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Config {
    /// Whether the daemon also listens on the Restricted Socket.
    pub(super) restricted: bool,
}

impl Config {
    /// Reads the directory's config. One that cannot be read, or that says anything this broker
    /// does not know, is refused rather than partly followed.
    pub(super) fn read(directory: &Path) -> Result<Self, Failure> {
        let text = match fs::read_to_string(directory.join(CONFIG)) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(Failure::refused(format!(
                    "the daemon could not read {CONFIG} ({error})."
                )));
            }
        };
        parse(&text).map_err(|why| Failure::refused(format!("{CONFIG} {}.", printable(&why))))
    }
}

fn parse(text: &str) -> Result<Config, String> {
    let document = toml_edit::Document::parse(text).map_err(|error| {
        let error = error.to_string();
        let first = error.lines().next().unwrap_or_default().trim().to_owned();
        format!("is not TOML ({first})")
    })?;
    let mut config = Config::default();
    for (key, item) in document.as_table() {
        match key {
            "restricted" => config.restricted = restricted(item)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(config)
}

/// The `[restricted]` table.
fn restricted(item: &Item) -> Result<bool, String> {
    let table: &dyn TableLike = item
        .as_table_like()
        .ok_or("has restricted, which is not a table")?;
    let mut enabled = false;
    for (key, value) in table.iter() {
        match key {
            "enabled" => {
                enabled = value.as_bool().ok_or(
                    "says restricted.enabled is not a boolean; restricted.enabled is true or false",
                )?;
            }
            _ => return Err(unknown(&format!("restricted.{key}"))),
        }
    }
    Ok(enabled)
}

fn unknown(key: &str) -> String {
    format!("has the unknown key {key}; the only key is restricted.enabled")
}
