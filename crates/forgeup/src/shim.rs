//! The shared Tool Shim writer. Seam implementations write shims through it in
//! [`ServiceManager::install_tool`](crate::service::ServiceManager::install_tool).

use crate::home::ForgeHome;
use forge_tool_contract::ToolName;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
};

/// The first line after the shebang of every shim forgeup writes.
pub const SHIM_MARKER: &str = "# Written by forgeup install, which replaces this file.";

/// The shim's text: a POSIX `sh` script with its Forge Home written in, single-quoted. The
/// caller must have checked the Forge Home with [`ForgeHome::check_writable`], which makes the
/// quoting safe.
#[must_use]
pub fn shim_text(home: &ForgeHome, tool: &ToolName) -> String {
    let root = home.root().display();
    let program = tool.program_name();
    let variable = tool.dir_variable();
    format!(
        r#"#!/bin/sh
{SHIM_MARKER}
# Runs the {program} pinned in the Profile FORGE_PROFILE names, or the Default Profile.
home='{root}'
if [ -n "${{FORGE_HOME:-}}" ] && [ "$FORGE_HOME" != "$home" ]; then
    echo "{program}: FORGE_HOME is $FORGE_HOME, but this shim belongs to Forge Home $home" >&2
    exit 1
fi
profile=${{FORGE_PROFILE:-default}}
valid=yes
case $profile in
    [!abcdefghijklmnopqrstuvwxyz]* | *[!abcdefghijklmnopqrstuvwxyz0123456789-]*) valid=no ;;
esac
if [ "${{#profile}}" -gt 32 ]; then valid=no; fi
link="$home/profiles/$profile/{program}"
if [ "$valid" = no ] || [ ! -L "$link" ]; then
    echo "{program}: Profile $profile does not contain {tool}; run: forgeup pin {tool} <key> --profile $profile" >&2
    exit 127
fi
{variable}="$home/profiles/$profile/{tool}"
export {variable}
exec "$link" "$@"
"#
    )
}

/// What is at a Tool's shim path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FoundShim {
    /// Nothing.
    Nothing,
    /// A file with [`SHIM_MARKER`] as its second line: forgeup's to replace or remove.
    Ours,
    /// Anything else, which forgeup leaves alone.
    Foreign,
}

/// Looks at `bin/forge-<tool>` without following a link.
///
/// # Errors
///
/// A failure to read it, other than its absence.
pub(crate) fn find_shim(home: &ForgeHome, tool: &ToolName) -> io::Result<FoundShim> {
    let path = home.shim(tool);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FoundShim::Nothing),
        Err(error) => return Err(error),
        Ok(meta) if !meta.is_file() => return Ok(FoundShim::Foreign),
        Ok(_) => {}
    }
    let bytes = fs::read(&path)?;
    let ours = bytes.split(|&byte| byte == b'\n').nth(1) == Some(SHIM_MARKER.as_bytes());
    Ok(if ours {
        FoundShim::Ours
    } else {
        FoundShim::Foreign
    })
}

/// Writes the shim at `bin/forge-<tool>`, mode 0755, through a temp file renamed into place.
/// Creates `bin/` if needed.
///
/// # Errors
///
/// A failure to write; the temp file is then removed.
pub fn write_shim(home: &ForgeHome, tool: &ToolName) -> io::Result<()> {
    let bin = home.bin_dir();
    home.ensure_dir(&bin)?;
    let temp = ForgeHome::temp_path(&bin, &tool.program_name());
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o755)
            .open(&temp)?;
        file.write_all(shim_text(home, tool).as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, home.shim(tool))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}
