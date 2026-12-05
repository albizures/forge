//! The systemd implementation of the seam: one user template unit `forge-<tool>@.service` per
//! Tool, one instance per Profile. Ported from the broker's `service` module (copied, not
//! shared: forgeup can't depend on the broker crate).
//!
//! Templates live in `$HOME/.local/share/systemd/user`, ignoring `XDG_*`, so the user's own
//! overrides in `~/.config/systemd/user` win. Writing or removing a template runs
//! `daemon-reload`. forgeup never enables linger.

mod runner;
mod unit;

#[cfg(test)]
mod tests;

use runner::CommandRunner;

use super::{
    Checks, Installed, Instance, InstanceState, LeftAlone, LogSelection, ServiceError,
    ServiceManager, Template, TemplateOwner, UnitState,
};
use crate::{
    home::ForgeHome,
    profile::ProfileName,
    shim::{self, FoundShim},
};
use forge_tool_contract::ToolName;
use std::{
    ffi::OsString,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
use unit::Found;

/// The `show` properties `state` reads.
const STATE_PROPERTIES: &str = "ActiveState,SubState,ExecMainStatus,NRestarts,UnitFileState";

/// Where the systemd implementation looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SystemdPaths {
    /// The user unit directory, `$HOME/.local/share/systemd/user`; `None` without `HOME`.
    pub(crate) units: Option<PathBuf>,
    /// What exists when systemd is init: `/run/systemd/system`.
    pub(crate) init_marker: PathBuf,
    /// What exists when the journal is persistent: `/var/log/journal`.
    pub(crate) journal: PathBuf,
}

/// The seam on systemd's user service manager.
pub struct Systemd {
    paths: SystemdPaths,
    user: Option<OsString>,
    runner: Box<dyn CommandRunner>,
}

impl Systemd {
    /// The production implementation for the user whose `HOME` and `USER` these are.
    #[must_use]
    pub fn new(home: Option<&Path>, user: Option<OsString>) -> Self {
        Self::with(
            SystemdPaths {
                units: home
                    .filter(|home| home.is_absolute())
                    .map(|home| home.join(".local/share/systemd/user")),
                init_marker: PathBuf::from("/run/systemd/system"),
                journal: PathBuf::from("/var/log/journal"),
            },
            user,
            Box::new(runner::Processes {
                limit: Duration::from_secs(90),
            }),
        )
    }

    pub(crate) fn with(
        paths: SystemdPaths,
        user: Option<OsString>,
        runner: Box<dyn CommandRunner>,
    ) -> Self {
        Self {
            paths,
            user,
            runner,
        }
    }

    fn is_init(&self) -> bool {
        self.paths.init_marker.is_dir()
    }

    fn units(&self) -> Result<&Path, ServiceError> {
        self.paths.units.as_deref().ok_or_else(|| {
            ServiceError::Failed(
                "HOME is not set to an absolute path, so the systemd user unit directory is unknown"
                    .to_owned(),
            )
        })
    }

    fn template(&self, tool: &ToolName) -> Result<PathBuf, ServiceError> {
        Ok(self.units()?.join(template_name(tool)))
    }

    fn find(path: &Path) -> Result<Found, ServiceError> {
        unit::find(path).map_err(|error| {
            ServiceError::Failed(format!("could not read {} ({error})", path.display()))
        })
    }

    /// Runs `systemctl --user <args>` and returns its standard output.
    fn systemctl(&self, args: &[&str]) -> Result<String, ServiceError> {
        let args: Vec<String> = std::iter::once("--user")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        self.checked("systemctl", &args)
    }

    fn checked(&self, program: &str, args: &[String]) -> Result<String, ServiceError> {
        self.checked_unless(program, args, |_| false)
    }

    /// Like [`Self::checked`], but a failure whose standard error `tolerated` accepts counts as
    /// success.
    fn checked_unless(
        &self,
        program: &str,
        args: &[String],
        tolerated: impl Fn(&str) -> bool,
    ) -> Result<String, ServiceError> {
        let output = self
            .runner
            .output(program, args)
            .map_err(ServiceError::Failed)?;
        if output.success || tolerated(&output.stderr) {
            Ok(output.stdout)
        } else {
            Err(ServiceError::Failed(runner::failure(
                program,
                args,
                &output.status,
                &output.stderr,
            )))
        }
    }

    /// Reloads the manager after a template changed. Skipped when systemd isn't init: the
    /// template is still written, for when it is.
    fn reload(&self, what: &str) -> Result<(), ServiceError> {
        if !self.is_init() {
            return Ok(());
        }
        self.systemctl(&["daemon-reload"])
            .map(drop)
            .map_err(|error| ServiceError::Failed(format!("{what}, but {error}")))
    }

    /// Refuses a lifecycle request on an instance whose template isn't this Forge Home's.
    fn check_lifecycle(&self, home: &ForgeHome, tool: &ToolName) -> Result<(), ServiceError> {
        self.check_init(tool)?;
        let path = self.template(tool)?;
        match Self::find(&path)? {
            Found::Ours { home: owner, .. } if owner != home.root() => {
                Err(ServiceError::OtherHome {
                    unit: template_name(tool),
                    home: owner,
                })
            }
            Found::Foreign => Err(ServiceError::Failed(
                LeftAlone::Foreign { path }.to_string(),
            )),
            Found::Ours { .. } | Found::Nothing => Ok(()),
        }
    }

    /// The Tools whose templates this Forge Home wrote, in name order.
    fn owned_tools(&self, home: &ForgeHome) -> Result<Vec<ToolName>, ServiceError> {
        Ok(self
            .find_templates(home)?
            .into_iter()
            .filter(|template| template.owner == TemplateOwner::ThisHome)
            .map(|template| template.tool)
            .collect())
    }

    /// Every `forge-<tool>@.service` in the unit directory, with its owner, in Tool order.
    fn find_templates(&self, home: &ForgeHome) -> Result<Vec<Template>, ServiceError> {
        let units = self.units()?;
        let entries = match fs::read_dir(units) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(ServiceError::Failed(format!(
                    "could not read {} ({error})",
                    units.display()
                )));
            }
            Ok(entries) => entries,
        };
        let mut templates = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                ServiceError::Failed(format!("could not read {} ({error})", units.display()))
            })?;
            let name = entry.file_name();
            let Some(tool) = name
                .to_str()
                .and_then(|name| name.strip_prefix("forge-"))
                .and_then(|name| name.strip_suffix("@.service"))
                .and_then(|name| ToolName::new(name).ok())
            else {
                continue;
            };
            let path = entry.path();
            let owner = match Self::find(&path)? {
                Found::Nothing => continue,
                Found::Ours { home: owner, .. } if owner == home.root() => TemplateOwner::ThisHome,
                Found::Ours { home: owner, .. } => TemplateOwner::OtherHome(owner),
                Found::Foreign => TemplateOwner::Foreign,
            };
            templates.push(Template { tool, path, owner });
        }
        templates.sort_by(|a, b| a.tool.cmp(&b.tool));
        Ok(templates)
    }

    /// The `PATH` in the user manager's environment.
    fn manager_path(&self) -> Option<OsString> {
        let environment = self.systemctl(&["show-environment"]).ok()?;
        environment
            .lines()
            .find_map(|line| line.strip_prefix("PATH="))
            .map(OsString::from)
    }

    /// Whether `loginctl` says linger is on for the user.
    fn linger(&self) -> Option<bool> {
        let user = self.user.as_ref()?.to_str()?;
        let args = ["show-user", user, "--property=Linger", "--value"].map(str::to_owned);
        match self.checked("loginctl", &args).ok()?.trim() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        }
    }

    /// Whether the user journal is readable and kept on disk.
    fn journal_persistent(&self) -> Option<bool> {
        let args = ["--user", "--quiet", "--lines=0"].map(str::to_owned);
        let readable = self.runner.output("journalctl", &args).ok()?.success;
        Some(readable && self.paths.journal.is_dir())
    }
}

/// `forge-<tool>@.service`.
fn template_name(tool: &ToolName) -> String {
    format!("{}@.service", tool.program_name())
}

/// `forge-<tool>@<profile>.service`.
fn instance_name(tool: &ToolName, profile: &ProfileName) -> String {
    format!("{}@{profile}.service", tool.program_name())
}

/// Maps `systemctl show` properties to the seam's state.
fn parse_state(shown: &str) -> Result<InstanceState, ServiceError> {
    let property = |key: &str| {
        shown
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_default()
    };
    let unexpected = |key: &str| {
        ServiceError::Failed(format!(
            "systemd reported {key}={:?}, which forgeup doesn't know",
            property(key)
        ))
    };
    let state = match (property("ActiveState"), property("SubState")) {
        ("inactive", _) => UnitState::Stopped,
        ("failed", _) => UnitState::Failed {
            exit: property("ExecMainStatus")
                .parse()
                .map_err(|_| unexpected("ExecMainStatus"))?,
        },
        (_, sub) if sub.starts_with("auto-restart") => UnitState::Restarting {
            count: property("NRestarts")
                .parse()
                .map_err(|_| unexpected("NRestarts"))?,
        },
        ("active" | "activating" | "deactivating" | "reloading" | "refreshing", _) => {
            UnitState::Running
        }
        _ => return Err(unexpected("ActiveState")),
    };
    let enabled = matches!(
        property("UnitFileState"),
        "enabled" | "enabled-runtime" | "linked" | "linked-runtime"
    );
    Ok(InstanceState { state, enabled })
}

impl ServiceManager for Systemd {
    fn install_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        home.check_writable().map_err(ServiceError::Failed)?;
        let path = self.template(tool)?;
        let mut left_alone = Vec::new();
        let shim = home.shim(tool);
        let written = match shim::find_shim(home, tool) {
            Ok(FoundShim::Foreign) => {
                left_alone.push(LeftAlone::Foreign { path: shim });
                Ok(())
            }
            Ok(FoundShim::Nothing | FoundShim::Ours) => shim::write_shim(home, tool),
            Err(error) => Err(error),
        };
        written.map_err(|error| {
            ServiceError::Failed(format!("could not write the {tool} shim ({error})"))
        })?;
        let wanted = unit::text(home, tool);
        let new = match Self::find(&path)? {
            Found::Foreign => {
                left_alone.push(LeftAlone::Foreign { path });
                return Ok(Installed { left_alone });
            }
            Found::Ours { home: owner, .. } if owner != home.root() => {
                left_alone.push(LeftAlone::OtherHome { path, home: owner });
                return Ok(Installed { left_alone });
            }
            Found::Ours { text, .. } if text == wanted => return Ok(Installed { left_alone }),
            Found::Ours { .. } => false,
            Found::Nothing => true,
        };
        unit::write(&path, &wanted, new).map_err(|error| {
            ServiceError::Failed(format!("could not write {} ({error})", path.display()))
        })?;
        self.reload(&format!("{} is written", path.display()))?;
        Ok(Installed { left_alone })
    }

    fn remove_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        let path = self.template(tool)?;
        let mut left_alone = Vec::new();
        match Self::find(&path)? {
            Found::Ours { home: owner, .. } if owner != home.root() => {
                return Err(ServiceError::OtherHome {
                    unit: template_name(tool),
                    home: owner,
                });
            }
            Found::Ours { .. } => {
                unit::remove(&path).map_err(|error| {
                    ServiceError::Failed(format!("could not remove {} ({error})", path.display()))
                })?;
                self.reload(&format!("{} is removed", path.display()))?;
            }
            Found::Foreign => left_alone.push(LeftAlone::Foreign { path }),
            Found::Nothing => {}
        }
        let shim = home.shim(tool);
        let found = shim::find_shim(home, tool).map_err(|error| {
            ServiceError::Failed(format!("could not read {} ({error})", shim.display()))
        })?;
        match found {
            FoundShim::Nothing => {}
            FoundShim::Ours => unit::remove(&shim).map_err(|error| {
                ServiceError::Failed(format!("could not remove {} ({error})", shim.display()))
            })?,
            FoundShim::Foreign => left_alone.push(LeftAlone::Foreign { path: shim }),
        }
        Ok(Installed { left_alone })
    }

    fn check_init(&self, tool: &ToolName) -> Result<(), ServiceError> {
        if self.is_init() {
            Ok(())
        } else {
            Err(ServiceError::NotInit {
                tool: Some(tool.clone()),
            })
        }
    }

    fn start(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        self.check_lifecycle(home, tool)?;
        self.systemctl(&["enable", "--now", &instance_name(tool, profile)])
            .map(drop)
    }

    fn stop(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        self.check_lifecycle(home, tool)?;
        let instance = instance_name(tool, profile);
        self.systemctl(&["disable", "--now", &instance])?;
        // `disable --now` leaves an instance that failed loaded as "failed"; clearing that makes
        // a stopped instance leave `systemctl --user list-units`. One that isn't loaded is gone
        // already.
        let args = ["--user", "reset-failed", instance.as_str()].map(str::to_owned);
        self.checked_unless("systemctl", &args, |said| said.contains("not loaded"))
            .map(drop)
    }

    fn restart(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        self.check_lifecycle(home, tool)?;
        self.systemctl(&["restart", &instance_name(tool, profile)])
            .map(drop)
    }

    fn state(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<InstanceState, ServiceError> {
        if !self.is_init() {
            return Ok(InstanceState::STOPPED);
        }
        let property = format!("--property={STATE_PROPERTIES}");
        let shown = self.systemctl(&["show", &property, &instance_name(tool, profile)])?;
        parse_state(&shown)
    }

    fn instances(
        &self,
        home: &ForgeHome,
        profile: Option<&ProfileName>,
    ) -> Result<Vec<Instance>, ServiceError> {
        if !self.is_init() {
            return Ok(Vec::new());
        }
        let profiles = match profile {
            Some(profile) => vec![profile.clone()],
            None => home.profiles().map_err(|error| {
                ServiceError::Failed(format!(
                    "could not read {} ({error})",
                    home.profiles_dir().display()
                ))
            })?,
        };
        let mut instances = Vec::new();
        for tool in self.owned_tools(home)? {
            for profile in &profiles {
                let state = self.state(home, &tool, profile)?;
                let pinned = fs::symlink_metadata(home.pin_link(profile, &tool)).is_ok();
                if pinned || state != InstanceState::STOPPED {
                    instances.push(Instance {
                        tool: tool.clone(),
                        profile: profile.clone(),
                        state,
                    });
                }
            }
        }
        Ok(instances)
    }

    fn logs(
        &self,
        _home: &ForgeHome,
        selection: &LogSelection,
        follow: bool,
        lines: Option<usize>,
        out: &mut dyn Write,
    ) -> Result<(), ServiceError> {
        if !self.is_init() {
            return Err(ServiceError::NotInit {
                tool: selection.tool().cloned(),
            });
        }
        let units = match selection {
            LogSelection::Instance { tool, profile } => instance_name(tool, profile),
            LogSelection::Tool(tool) => format!("{}@*.service", tool.program_name()),
            LogSelection::Profile(profile) => format!("forge-*@{profile}.service"),
            LogSelection::All => "forge-*@*.service".to_owned(),
        };
        let mut args = vec![
            "--user".to_owned(),
            "--no-pager".to_owned(),
            "-u".to_owned(),
            units,
        ];
        if let Some(lines) = lines {
            args.extend(["-n".to_owned(), lines.to_string()]);
        }
        if follow {
            args.push("-f".to_owned());
        }
        self.runner
            .stream("journalctl", &args, out)
            .map_err(ServiceError::Failed)
    }

    fn checks(&self, _home: &ForgeHome) -> Checks {
        if !self.is_init() {
            return Checks {
                systemd_is_init: false,
                linger: None,
                journal_persistent: None,
                manager_path: None,
            };
        }
        Checks {
            systemd_is_init: true,
            linger: self.linger(),
            journal_persistent: self.journal_persistent(),
            manager_path: self.manager_path(),
        }
    }

    fn templates(&self, home: &ForgeHome) -> Result<Vec<Template>, ServiceError> {
        self.find_templates(home)
    }
}
