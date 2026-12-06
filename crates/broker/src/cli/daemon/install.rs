//! `forge-broker daemon install`.
use super::{Caller, Stopped};
use crate::{
    paths,
    service::{self, Systemctl},
};

pub(super) fn run(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    service::check_caller("install", caller.env)?;
    let systemctl = Systemctl::find(caller.env, caller.limits.service)?;
    let installed = service::install(caller.env, &systemctl)?;
    writeln!(
        caller.stdout,
        "installed: {}, enabled and started.\n\
         It starts at boot if lingering is on for this user (loginctl enable-linger), else at login.\n\
         {}next: {}",
        paths::shown(&installed.unit, caller.env),
        installed
            .left
            .map_or_else(String::new, |left| format!("note: {left}.\n")),
        if installed.replaced {
            "forge-broker daemon restart, if it was already running"
        } else {
            "forge-broker daemon status"
        }
    )?;
    Ok(())
}
