//! Whether a vendor would start in a directory without asking its user to trust it. Its files are
//! only read; granting is the user's.
use crate::{account::Account, identity::Vendor};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

/// Why a directory is not known to be trusted.
pub(crate) enum Untrusted {
    /// Nothing that was found says so.
    NotSaid,
    /// What says so cannot be read, for this reason.
    Unreadable(String),
}

/// Looks for a decision of the account's user on a directory or one that it is in. The directory
/// must be absolute, with no links.
pub(crate) fn check(vendor: Vendor, account: &Account, directory: &Path) -> Result<(), Untrusted> {
    let unreadable = |reason: String| Untrusted::Unreadable(reason);
    let text = match fs::read_to_string(&account.trust) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Err(Untrusted::NotSaid),
        Err(error) => return Err(unreadable(error.to_string())),
    };
    let unfamiliar = |_| unreadable("its form is not one that broker knows".to_owned());
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let trusted = match vendor {
        Vendor::Claude => {
            let file: ClaudeFile = serde_json::from_str(text).map_err(unfamiliar)?;
            directory.ancestors().any(|above| {
                above
                    .to_str()
                    .and_then(|above| file.projects.get(above))
                    .is_some_and(|project| project.accepted)
            })
        }
        Vendor::Pi => {
            let file: BTreeMap<String, Option<bool>> =
                serde_json::from_str(text).map_err(unfamiliar)?;
            // Either decision keeps Pi from asking.
            directory.ancestors().any(|above| {
                above
                    .to_str()
                    .and_then(|above| file.get(above))
                    .is_some_and(Option::is_some)
            })
        }
    };
    if trusted {
        Ok(())
    } else {
        Err(Untrusted::NotSaid)
    }
}

#[derive(Deserialize)]
struct ClaudeFile {
    #[serde(default)]
    projects: BTreeMap<String, ClaudeProject>,
}

#[derive(Deserialize)]
struct ClaudeProject {
    #[serde(default, rename = "hasTrustDialogAccepted")]
    accepted: bool,
}
