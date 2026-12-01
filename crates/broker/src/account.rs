//! Which of a vendor's accounts a Child runs in. Each is a directory of the vendor's.
use crate::{
    failure::Failure,
    identity::Vendor,
    paths::{Env, home},
};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

impl Vendor {
    /// The variable that tells the vendor's program its account directory.
    pub(crate) fn account_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Pi => "PI_CODING_AGENT_DIR",
        }
    }
}

/// An account directory on this machine.
pub(crate) struct Account {
    pub(crate) directory: PathBuf,
    /// Where the vendor keeps which directories its user trusts.
    pub(crate) trust: PathBuf,
    /// Whether it was said which, rather than left to the vendor.
    pub(crate) said: bool,
}

impl Account {
    /// The one that is wanted, or else that of the caller's environment, or else the vendor's
    /// own choice.
    pub(crate) fn find(
        vendor: Vendor,
        wanted: Option<&Path>,
        here: &Path,
        env: &Env,
    ) -> Result<Self, Failure> {
        let variable = env
            .get(OsStr::new(vendor.account_variable()))
            .map(Path::new)
            .filter(|directory| !directory.as_os_str().is_empty());
        if let Some(directory) = wanted.or(variable) {
            let directory = here.join(directory);
            let trust = match vendor {
                Vendor::Claude => directory.join(".claude.json"),
                Vendor::Pi => directory.join("trust.json"),
            };
            return Ok(Self {
                directory,
                trust,
                said: true,
            });
        }
        let home = home(env)
            .ok_or_else(|| Failure::refused("HOME does not say where your accounts are."))?;
        let (directory, trust) = match vendor {
            // Not in the directory, unlike that of an account that was said.
            Vendor::Claude => (home.join(".claude"), home.join(".claude.json")),
            Vendor::Pi => (home.join(".pi/agent"), home.join(".pi/agent/trust.json")),
        };
        Ok(Self {
            directory,
            trust,
            said: false,
        })
    }
}
