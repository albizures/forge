//! Where the daemon keeps its files. `XDG_DATA_HOME` is ignored, so that the daemon and every
//! shell agree. `FORGE_RECORDS_DIR` alone selects the directory; the only other Forge variable
//! read, `FORGE_RECORDS_LOG`, only sets the daemon's log level.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

pub(crate) const SOCKET: &str = "records.sock";
pub(crate) const DATABASE: &str = "records.sqlite3";

pub(crate) type Env = BTreeMap<OsString, OsString>;

fn home(env: &Env) -> Option<PathBuf> {
    let home = env.get(OsStr::new("HOME"))?;
    Path::new(home).is_absolute().then(|| home.into())
}

/// The directory: `FORGE_RECORDS_DIR` unless it is empty, else in the home directory. A relative
/// one is relative to the current directory.
pub(crate) fn directory(env: &Env) -> Option<PathBuf> {
    match env.get(OsStr::new("FORGE_RECORDS_DIR")) {
        Some(directory) if !directory.is_empty() => Some(directory.into()),
        _ => Some(home(env)?.join(".local/share/forge-records")),
    }
}

/// Why there is no [`directory`].
pub(crate) const NO_DIRECTORY: &str = "neither FORGE_RECORDS_DIR nor HOME names a directory.";

/// Shows a path with the home directory as `~`.
pub(crate) fn shown(path: &Path, env: &Env) -> String {
    let rest = home(env).and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned));
    printable(&match rest {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    })
}

/// A path as [`printable`] text, any part that isn't UTF-8 replaced.
pub(crate) fn printable_path(path: &Path) -> String {
    printable(&path.to_string_lossy())
}

/// Escapes what could imitate other output, such as a newline in a directory's name.
pub(crate) fn printable(text: &str) -> String {
    text.chars()
        .flat_map(|character| {
            let escaped = character.is_control() || matches!(character, '\u{2028}' | '\u{2029}');
            escaped
                .then(|| character.escape_default())
                .into_iter()
                .flatten()
                .chain((!escaped).then_some(character))
        })
        .collect()
}
