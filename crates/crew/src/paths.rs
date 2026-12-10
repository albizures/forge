//! Where the daemon keeps its files. `XDG_DATA_HOME` is ignored, so that the daemon and every
//! shell agree. `FORGE_CREW_DIR` alone selects the directory; the only other Forge variable
//! read, `FORGE_CREW_LOG`, only sets the daemon's log level.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

pub(crate) const SOCKET: &str = "crew.sock";
pub(crate) const LOCK: &str = "crew.lock";
pub(crate) const DATABASE: &str = "crew.sqlite3";
pub(crate) const BACKUPS: &str = "backups";
/// The signing key, PASERK `k4.secret`, owner-only.
pub(crate) const KEY: &str = "identity.key";
/// Each headless Start's output, `s<n>.log`, kept for good.
pub(crate) const LOGS: &str = "logs";
/// The transient launch files, which the launcher deletes before it runs anything.
pub(crate) const LAUNCHES: &str = "launches";
/// The links named after each Kind through which crew's binary runs as the launcher.
pub(crate) const LAUNCHERS: &str = "launchers";

pub(crate) type Env = BTreeMap<OsString, OsString>;

pub(crate) fn home(env: &Env) -> Option<PathBuf> {
    let home = env.get(OsStr::new("HOME"))?;
    Path::new(home).is_absolute().then(|| home.into())
}

/// The directory: `FORGE_CREW_DIR` unless it is empty, else in the home directory. A relative
/// one is relative to the current directory.
pub(crate) fn directory(env: &Env) -> Option<PathBuf> {
    match env.get(OsStr::new("FORGE_CREW_DIR")) {
        Some(directory) if !directory.is_empty() => Some(directory.into()),
        _ => Some(home(env)?.join(".local/share/forge-crew")),
    }
}

/// Why there is no [`directory`].
pub(crate) const NO_DIRECTORY: &str = "neither FORGE_CREW_DIR nor HOME names a directory.";

/// The socket a client uses.
pub(crate) fn client_socket(env: &Env) -> Option<PathBuf> {
    Some(directory(env)?.join(SOCKET))
}

/// Shows a path with the home directory as `~`.
pub(crate) fn shown(path: &Path, env: &Env) -> String {
    let rest = home(env).and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned));
    printable(&match rest {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    })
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
