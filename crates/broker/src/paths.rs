//! Where the daemon keeps its files. `XDG_DATA_HOME` is ignored, so that the daemon and every
//! shell agree.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

pub(crate) const SOCKET: &str = "broker.sock";
pub(crate) const LOCK: &str = "broker.lock";
pub(crate) const DATABASE: &str = "broker.sqlite3";
pub(crate) const BACKUPS: &str = "backups";

pub(crate) type Env = BTreeMap<OsString, OsString>;

pub(crate) fn home(env: &Env) -> Option<PathBuf> {
    let home = env.get(OsStr::new("HOME"))?;
    Path::new(home).is_absolute().then(|| home.into())
}

/// The daemon's directory, unless it is told another.
pub(crate) fn default_directory(env: &Env) -> Option<PathBuf> {
    Some(home(env)?.join(".local/share/broker"))
}

/// The socket a client uses. `BROKER_SOCKET` wins, with no fallback, even if it is empty.
pub(crate) fn client_socket(env: &Env) -> Option<PathBuf> {
    match env.get(OsStr::new("BROKER_SOCKET")) {
        Some(socket) => Some(socket.into()),
        None => Some(default_directory(env)?.join(SOCKET)),
    }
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
