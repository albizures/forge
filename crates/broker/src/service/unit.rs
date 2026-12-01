//! The unit's text and file.
use super::UNIT;
use crate::{failure::Failure, ids};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

/// The first line of every unit this broker writes, by which it knows them later. Every version
/// must keep it.
const MARKER: &str = "# Written by broker daemon install, which replaces this file. To change it: systemctl --user edit broker";

/// What a daemon whose migration failed exits with; another start would not help.
const MIGRATION_FAILED: u8 = crate::Word::MigrationFailed.exit_code();

/// The unit that runs this binary.
pub(super) fn text(binary: &Path) -> Result<String, Failure> {
    let binary = binary
        .to_str()
        .filter(|path| path.starts_with('/') && !path.contains(special))
        .ok_or_else(|| {
            Failure::refused(
                "the path of this binary holds characters that a systemd unit cannot take as they are.",
            )
        })?;
    Ok(format!(
        "{MARKER}
[Unit]
Description=Broker, which carries Messages between coding agents

[Service]
Type=exec
ExecStart=\"{binary}\" daemon run
Restart=on-failure
RestartSec=5
RestartPreventExitStatus={MIGRATION_FAILED}
TimeoutStopSec=15

[Install]
WantedBy=default.target
"
    ))
}

/// What systemd gives a meaning to, even within quotes.
fn special(character: char) -> bool {
    character.is_control() || matches!(character, '"' | '\'' | '\\' | '%' | '$')
}

/// What is in the unit's place.
#[derive(Eq, PartialEq)]
pub(super) enum Found {
    Nothing,
    /// A unit this broker wrote, with this text.
    Ours(String),
    Foreign,
}

/// Looks without following a link, which is always someone else's.
pub(super) fn find(path: &Path) -> io::Result<Found> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Found::Nothing),
        Err(error) => return Err(error),
        Ok(found) if !found.is_file() => return Ok(Found::Foreign),
        Ok(_) => {}
    }
    let text = String::from_utf8(fs::read(path)?).unwrap_or_default();
    Ok(if text.lines().next() == Some(MARKER) {
        Found::Ours(text)
    } else {
        Found::Foreign
    })
}

/// Puts a unit in its place whole. A `new` one never takes the place of anything that appeared
/// meanwhile.
pub(super) fn write(directory: &Path, text: &str, new: bool) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let id = ids::uuid().map_err(|error| io::Error::other(error.to_string()))?;
    let unfinished = Unfinished(directory.join(format!(".{UNIT}.{id}")));
    let mut file = File::create_new(&unfinished.0)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    let path = directory.join(UNIT);
    if new {
        fs::hard_link(&unfinished.0, &path)
    } else {
        fs::rename(&unfinished.0, &path)
    }
}

/// A file that does not outlive its use.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        // It is gone if it was renamed; otherwise systemd does not read it under this name.
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::{Found, find, text, write};
    use std::{fs, path::Path};

    #[test]
    fn a_binary_that_systemd_would_read_otherwise_is_refused() {
        for path in [
            "/a/100%/broker",
            "/a/$HOME/broker",
            "/a/\"b/broker",
            "/a/b\\c/broker",
            "/a/b\nExecStartPre=/bin/c/broker",
            "broker",
        ] {
            text(Path::new(path)).unwrap_err();
        }
        let spaced = text(Path::new("/a b/broker")).unwrap();
        assert!(spaced.contains("\nExecStart=\"/a b/broker\" daemon run\n"));
    }

    #[test]
    fn a_unit_that_appears_meanwhile_is_not_replaced_by_a_new_one() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("broker.service");
        fs::write(&path, "theirs").unwrap();
        write(directory.path(), "ours", true).unwrap_err();
        assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(find(&path).unwrap() == Found::Foreign);
    }
}
