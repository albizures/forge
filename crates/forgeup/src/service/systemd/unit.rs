//! The template's text and file.

use crate::home::ForgeHome;
use forge_tool_contract::ToolName;
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// What a daemon exits with when its store is refused or its migration failed; another start
/// would not help.
const NEEDS_AN_OPERATOR: u8 = 8;

/// The start of the ownership marker, the first line of every template forgeup writes. The
/// owning Forge Home follows it. Every version must keep it.
const MARKER_START: &str = "# Written by forgeup for Forge Home ";

/// The end of the ownership marker.
const MARKER_END: &str = ", which replaces this file.";

/// The template's text. The caller must have checked the Forge Home with
/// [`ForgeHome::check_writable`], so nothing in it needs escaping.
pub(super) fn text(home: &ForgeHome, tool: &ToolName) -> String {
    let root = home.root().display();
    let program = tool.program_name();
    format!(
        "{MARKER_START}{root}{MARKER_END}
[Service]
Type=exec
ExecStart=\"{root}/profiles/%i/{program}\" daemon run --dir \"{root}/profiles/%i/{tool}\"
Environment=FORGE_HOME={root} FORGE_PROFILE=%i
Restart=on-failure
RestartSec=5
RestartPreventExitStatus={NEEDS_AN_OPERATOR}
TimeoutStopSec=35

[Install]
WantedBy=default.target
"
    )
}

/// What is in a template's place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    Nothing,
    /// A template forgeup wrote for the Forge Home `home`, with this text.
    Ours {
        home: PathBuf,
        text: String,
    },
    /// A file without the ownership marker, or something that isn't a file.
    Foreign,
}

/// The Forge Home a template's first line names, if it is the ownership marker.
fn owner(text: &str) -> Option<PathBuf> {
    let first = text.lines().next()?;
    let home = first.strip_prefix(MARKER_START)?.strip_suffix(MARKER_END)?;
    Path::new(home).is_absolute().then(|| PathBuf::from(home))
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
    Ok(match owner(&text) {
        Some(home) => Found::Ours { home, text },
        None => Found::Foreign,
    })
}

/// Puts a template in its place whole. A `new` one never takes the place of anything that
/// appeared meanwhile.
pub(super) fn write(path: &Path, text: &str, new: bool) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("a unit path has no directory"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("a unit path has no file name"))?
        .to_string_lossy();
    fs::create_dir_all(directory)?;
    // Hidden, and not ending in `.service`, so systemd never reads it.
    let unfinished = directory.join(format!(
        ".{name}.forgeup-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = File::create_new(&unfinished)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        if new {
            fs::hard_link(&unfinished, path)
        } else {
            fs::rename(&unfinished, path)
        }
    })();
    match (written, remove(&unfinished)) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) => Err(error),
        (Ok(()), Err(left)) => Err(io::Error::new(
            left.kind(),
            format!("{} could not be removed ({left})", unfinished.display()),
        )),
        (Err(error), Err(left)) => Err(io::Error::new(
            error.kind(),
            format!(
                "{error}; {} could not be removed ({left})",
                unfinished.display()
            ),
        )),
    }
}

/// Removes a file; one that is already gone is fine.
pub(super) fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
