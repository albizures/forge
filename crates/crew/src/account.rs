//! The account folder an Agent runs in, and whether that account has trusted its working folder.
//! The Kind's files are only read; trusting a folder is the account's user's.
use crate::{
    failure::{Failure, Word},
    kind::Kind,
    paths::{Env, home, printable, shown},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

/// An account folder on this machine.
pub(crate) struct Account {
    /// The folder that was chosen, or none for the Kind's default.
    pub(crate) chosen: Option<PathBuf>,
    /// The folder itself, as the Kind finds it.
    folder: Option<PathBuf>,
    /// Where the Kind keeps the folders its user trusts.
    trust: Option<PathBuf>,
}

impl Account {
    /// `--account`, else the Kind's variable in the Caller's environment, else the Kind's
    /// default. A relative folder is inside `here`.
    pub(crate) fn find(kind: Kind, given: Option<&Path>, here: &Path, env: &Env) -> Self {
        let variable = env
            .get(OsStr::new(kind.account_variable()))
            .map(Path::new)
            .filter(|folder| !folder.as_os_str().is_empty());
        if let Some(folder) = given.or(variable) {
            let folder = lexical(&here.join(folder));
            let trust = match kind {
                Kind::Claude => folder.join(".claude.json"),
                Kind::Pi => folder.join("trust.json"),
            };
            return Self {
                chosen: Some(folder.clone()),
                folder: Some(folder),
                trust: Some(trust),
            };
        }
        let home = home(env);
        let (folder, trust) = match kind {
            // Beside the folder, unlike that of an account that was chosen.
            Kind::Claude => (
                home.as_ref().map(|home| home.join(".claude")),
                home.as_ref().map(|home| home.join(".claude.json")),
            ),
            Kind::Pi => (
                home.as_ref().map(|home| home.join(".pi/agent")),
                home.as_ref().map(|home| home.join(".pi/agent/trust.json")),
            ),
        };
        Self {
            chosen: None,
            folder,
            trust,
        }
    }

    /// Refuses a working folder (absolute, with no links) that the account has not trusted, nor
    /// any folder above it.
    pub(crate) fn check_trust(
        &self,
        kind: Kind,
        working_folder: &Path,
        env: &Env,
    ) -> Result<(), Failure> {
        let name = kind.name();
        let fix = format!(
            "Tell your user, who can trust it by starting {name} there once, or pass \
             --skip-trust-check."
        );
        let working = printable(&working_folder.to_string_lossy());
        let (Some(folder), Some(trust)) = (&self.folder, &self.trust) else {
            return Err(Failure::new(
                Word::FolderUntrusted,
                format!(
                    "HOME does not say where {name}'s default account is, so whether it trusts \
                     {working} cannot be read. {fix}"
                ),
            ));
        };
        let unreadable = |reason: &dyn std::fmt::Display| {
            Failure::new(
                Word::FolderUntrusted,
                format!(
                    "whether {name} trusts {working} cannot be read in {} ({reason}). {fix}",
                    shown(trust, env)
                ),
            )
        };
        let untrusted = || {
            Failure::new(
                Word::FolderUntrusted,
                format!(
                    "{name} has not trusted {working} in {}, so the Agent would stop at a trust \
                     prompt nobody sees. {fix}",
                    shown(folder, env)
                ),
            )
        };
        let text = match fs::read_to_string(trust) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(untrusted()),
            Err(error) => return Err(unreadable(&error)),
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let unfamiliar = "its form is not one that crew knows";
        let trusted = match kind {
            Kind::Claude => {
                let file: ClaudeFile =
                    serde_json::from_str(text).map_err(|_| unreadable(&unfamiliar))?;
                above(working_folder, |folder| {
                    file.projects
                        .get(folder)
                        .is_some_and(|project| project.accepted)
                })
            }
            Kind::Pi => {
                let file: BTreeMap<String, Option<bool>> =
                    serde_json::from_str(text).map_err(|_| unreadable(&unfamiliar))?;
                // Either decision keeps Pi from asking.
                above(working_folder, |folder| {
                    file.get(folder).is_some_and(Option::is_some)
                })
            }
        };
        if trusted { Ok(()) } else { Err(untrusted()) }
    }
}

/// The path with `.` and `..` worked out from its words alone, as a person would read it.
fn lexical(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other),
        }
    }
    clean
}

/// Whether the folder or one above it is one the test holds for.
fn above(folder: &Path, test: impl Fn(&str) -> bool) -> bool {
    folder
        .ancestors()
        .any(|above| above.to_str().is_some_and(&test))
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
