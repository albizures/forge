//! Installing the service.
use super::{
    Systemctl, UNIT,
    unit::{self, Found},
};
use crate::{
    failure::{Failure, Word},
    paths::{self, Env},
};
use std::{io, path::PathBuf};

/// What installing did.
pub(crate) struct Installed {
    pub(crate) unit: PathBuf,
    /// The unit had another text, which a daemon that runs may have been started with.
    pub(crate) replaced: bool,
    /// What is to be said of a file that is left over.
    pub(crate) left: Option<String>,
}

/// Writes the unit and has it enabled and started. It may be done again at any time.
pub(crate) fn install(env: &Env, systemctl: &Systemctl<'_>) -> Result<Installed, Failure> {
    let home =
        paths::home(env).ok_or_else(|| Failure::refused("HOME does not name a directory."))?;
    // `XDG_CONFIG_HOME` is ignored, because a shell's says nothing about the service manager's.
    let directory = home.join(".config/systemd/user");
    let path = directory.join(UNIT);
    let shown = paths::shown(&path, env);
    let binary = std::env::current_exe().map_err(|error| {
        Failure::refused(format!("the path of this binary is unknown ({error})."))
    })?;
    if !binary.is_file() {
        return Err(Failure::refused(
            "this binary was replaced or removed while it ran.",
        ));
    }
    let wanted = unit::text(&binary)?;
    let cannot = |what: &str, error: &io::Error| {
        Failure::refused(format!("{shown} could not be {what} ({error})."))
    };
    let found = unit::find(&path).map_err(|error| cannot("read", &error))?;
    let replaced = match &found {
        Found::Foreign => {
            return Err(Failure::refused(format!(
                "{shown} was not written by forge-broker daemon install. Nothing was changed."
            ))
            .next("move it away, then run forge-broker daemon install again."));
        }
        Found::Ours(text) => *text != wanted,
        Found::Nothing => false,
    };
    let left = if replaced || found == Found::Nothing {
        unit::write(&directory, &wanted, !replaced).map_err(|error| cannot("written", &error))?
    } else {
        None
    };
    systemctl.enable().map_err(|failed| {
        let left = left
            .as_ref()
            .map_or_else(String::new, |left| format!(" {left}."));
        Failure::new(
            Word::Failed,
            format!("the unit is written, but {failed}.{left}"),
        )
        .next("run forge-broker daemon install again once that is solved; it is safe to rerun.")
    })?;
    Ok(Installed {
        unit: path,
        replaced,
        left,
    })
}
