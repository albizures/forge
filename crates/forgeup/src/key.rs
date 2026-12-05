//! A build's key: `<version>+<commit12>`, with `.dirty-<sha256 12>` of the binary for a dirty
//! build. The key names the build's directory under `tools/<tool>/`.

use forge_tool_contract::Identity;
use sha2::{Digest, Sha256};
use std::{fmt::Write as _, fs, path::Path};

/// `<version>+<commit12>`, unchecked: the key a clean build with `identity` goes by.
pub(crate) fn clean_key(identity: &Identity) -> String {
    let commit = identity.commit.get(..12).unwrap_or(&identity.commit);
    format!("{}+{commit}", identity.version)
}

/// `<version>+<commit12>`, with `.dirty-<sha256 12>` of the binary for a dirty build.
pub(crate) fn build_key(identity: &Identity, binary: &Path) -> Result<String, String> {
    identity
        .commit
        .get(..12)
        .filter(|commit| commit.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| {
            format!(
                "its identity's commit {:?} is not a full git hash",
                identity.commit
            )
        })?;
    let version = &identity.version;
    let names_a_directory = !version.is_empty()
        && !version.starts_with('.')
        && version
            .chars()
            .all(|c| c.is_ascii_graphic() && c != '/' && c != '\\');
    if !names_a_directory {
        return Err(format!(
            "its identity's version {version:?} can't name a directory"
        ));
    }
    let mut key = clean_key(identity);
    if identity.dirty {
        let bytes = fs::read(binary).map_err(|error| error.to_string())?;
        key.push_str(".dirty-");
        for byte in &Sha256::digest(&bytes)[..6] {
            write!(key, "{byte:02x}").map_err(|error| error.to_string())?;
        }
    }
    Ok(key)
}
