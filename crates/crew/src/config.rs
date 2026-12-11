//! crew's optional `config.toml`, in its directory: what every Workshop Start needs beyond crew's
//! own. A missing file means no Workshop extras. A file that cannot be read, or that says anything
//! this crew does not know, refuses the daemon's start and the CLI's Starts, rather than being
//! partly followed.
use crate::{failure::Failure, paths::printable};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use toml_edit::{Item, TableLike};

pub(crate) const CONFIG: &str = "config.toml";

/// The variables crew gives every Agent itself, which the config may not set.
const CREW_OWN: [&str; 3] = ["FORGE_IDENTITY", "FORGE_CREW_LABEL", "FORGE_CREW_START"];

/// What the Operator chose in `config.toml`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Config {
    /// `[workshop.env]`: the names and values every Workshop Agent gets, in the file's order.
    pub(crate) workshop_env: Vec<(String, String)>,
    /// `[[workshop.tunnel]]`: the tunnels every Workshop Start requires.
    pub(crate) tunnels: Vec<Tunnel>,
}

/// A tunnel every Workshop Start requires: the workshop's `system` slot of this name must have
/// this host endpoint, the endpoint must exist, and the tunnel must be connected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Tunnel {
    pub(crate) slot: String,
    pub(crate) endpoint: PathBuf,
}

impl Config {
    /// Reads the directory's config.
    pub(crate) fn read(directory: &Path) -> Result<Self, Failure> {
        let path = directory.join(CONFIG);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(Failure::refused(format!(
                    "crew's {} cannot be read ({error}).",
                    printable(&path.to_string_lossy())
                )));
            }
        };
        parse(&text).map_err(|why| {
            Failure::refused(format!(
                "crew's {} {}.",
                printable(&path.to_string_lossy()),
                printable(&why)
            ))
        })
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
            "workshop" => workshop(item, &mut config)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(config)
}

/// The `[workshop]` table.
fn workshop(item: &Item, config: &mut Config) -> Result<(), String> {
    let table = item
        .as_table_like()
        .ok_or("has workshop, which is not a table")?;
    for (key, item) in table.iter() {
        match key {
            "env" => config.workshop_env = env(item)?,
            "tunnel" => config.tunnels = tunnels(item)?,
            _ => return Err(unknown(&format!("workshop.{key}"))),
        }
    }
    Ok(())
}

/// `[workshop.env]`: names of variables, each with a text value.
fn env(item: &Item) -> Result<Vec<(String, String)>, String> {
    let table = item
        .as_table_like()
        .ok_or("has workshop.env, which is not a table")?;
    let mut env = Vec::new();
    for (name, value) in table.iter() {
        if !is_variable_name(name) {
            return Err(format!(
                "names the variable {name} in workshop.env, which is no variable name"
            ));
        }
        if CREW_OWN.contains(&name) {
            return Err(format!(
                "sets {name} in workshop.env, which crew gives every Agent itself"
            ));
        }
        let value = value
            .as_str()
            .ok_or_else(|| format!("gives workshop.env.{name} a value that is not text"))?;
        env.push((name.to_owned(), value.to_owned()));
    }
    Ok(env)
}

/// `[[workshop.tunnel]]`: each with a `slot` and an absolute `endpoint`.
fn tunnels(item: &Item) -> Result<Vec<Tunnel>, String> {
    let tables = item
        .as_array_of_tables()
        .ok_or("has workshop.tunnel, which is not an array of tables ([[workshop.tunnel]])")?;
    tables
        .iter()
        .map(|table| tunnel(table as &dyn TableLike))
        .collect()
}

fn tunnel(table: &dyn TableLike) -> Result<Tunnel, String> {
    let (mut slot, mut endpoint) = (None, None);
    for (key, value) in table.iter() {
        let text = || {
            value
                .as_str()
                .ok_or_else(|| format!("gives a workshop.tunnel {key} that is not text"))
        };
        match key {
            "slot" => slot = Some(text()?.to_owned()),
            "endpoint" => endpoint = Some(PathBuf::from(text()?)),
            _ => return Err(unknown(&format!("workshop.tunnel.{key}"))),
        }
    }
    let slot = slot.ok_or("has a workshop.tunnel with no slot")?;
    let endpoint =
        endpoint.ok_or_else(|| format!("has workshop.tunnel {slot} with no endpoint"))?;
    if slot.is_empty() {
        return Err("has a workshop.tunnel whose slot is empty".to_owned());
    }
    if !endpoint.is_absolute() {
        return Err(format!(
            "gives workshop.tunnel {slot} the endpoint {}, which is not an absolute path",
            endpoint.display()
        ));
    }
    Ok(Tunnel { slot, endpoint })
}

fn is_variable_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn unknown(key: &str) -> String {
    format!(
        "has the unknown key {key}; the only keys are workshop.env and workshop.tunnel, with slot \
         and endpoint"
    )
}

#[cfg(test)]
mod tests {
    use super::{Config, Tunnel, parse};

    #[test]
    fn a_config_gives_the_workshop_env_and_tunnels() {
        let config = parse(
            r#"
[workshop.env]
TOOL_DIR = "/home/workshop/.tool"

[[workshop.tunnel]]
slot = "tool"
endpoint = "/run/tool.sock"
"#,
        )
        .unwrap();
        assert_eq!(
            config,
            Config {
                workshop_env: vec![("TOOL_DIR".into(), "/home/workshop/.tool".into())],
                tunnels: vec![Tunnel {
                    slot: "tool".into(),
                    endpoint: "/run/tool.sock".into()
                }],
            }
        );
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn anything_else_is_refused_with_the_reason() {
        for (text, why) in [
            ("colour = 1", "has the unknown key colour;"),
            ("[workshop]\nname = 1", "has the unknown key workshop.name;"),
            (
                "[[workshop.tunnel]]\nslot = \"a\"\nendpoint = \"/a\"\nport = 1",
                "has the unknown key workshop.tunnel.port;",
            ),
            (
                "[[workshop.tunnel]]\nslot = \"a\"\nendpoint = \"a.sock\"",
                "is not an absolute path",
            ),
            ("[[workshop.tunnel]]\nendpoint = \"/a\"", "with no slot"),
            (
                "[workshop.env]\nFORGE_IDENTITY = \"x\"",
                "crew gives every Agent",
            ),
            ("[workshop.env]\n\"A B\" = \"x\"", "no variable name"),
            ("[workshop.env]\nA = 1", "not text"),
            ("[workshop", "is not TOML"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(why), "{text}: {error}");
        }
    }
}
