//! The service-manager seam: the one place the platform's service manager is reached.
//!
//! The logic above it never sees systemd. Polling, identity matching, locking, Profile rules
//! and everything in the Tool Contract stay above it.
//!
//! Beyond the calls the spec lists, the seam has [`ServiceManager::check_init`], so lifecycle
//! commands refuse without systemd instead of reading a stopped state, and
//! [`ServiceManager::templates`], for `doctor`'s unit checks.

pub mod fake;
pub mod systemd;

use crate::{home::ForgeHome, profile::ProfileName};
use forge_tool_contract::ToolName;
use std::{ffi::OsString, fmt, io::Write, path::PathBuf};

/// The platform's service manager, as forgeup needs it.
///
/// Every method names the Forge Home it acts for; one manager serves any Forge Home.
pub trait ServiceManager {
    /// Writes the Tool's shim and service template if they are missing or stale. Idempotent.
    /// A template another Forge Home owns, or a Foreign file, is left alone and reported.
    ///
    /// # Errors
    ///
    /// A failure to write or to reload the service manager.
    fn install_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError>;

    /// Removes the Tool's shim and template. Idempotent. A template another Forge Home owns
    /// is refused, and a Foreign file is left alone and reported.
    ///
    /// # Errors
    ///
    /// [`ServiceError::OtherHome`], or a failure to remove or reload.
    fn remove_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError>;

    /// Refuses when the platform can't run the Tool's instances as services. `state` and
    /// `instances` still answer then, reporting nothing running, so `start`, `stop` and
    /// `restart` ask this first rather than conclude "already stopped" or "not running".
    ///
    /// # Errors
    ///
    /// [`ServiceError::NotInit`].
    fn check_init(&self, tool: &ToolName) -> Result<(), ServiceError>;

    /// Enables and starts the instance. Returns once the platform accepted the request.
    ///
    /// # Errors
    ///
    /// [`ServiceError::NotInit`], [`ServiceError::OtherHome`], or the platform's refusal.
    fn start(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError>;

    /// Disables and stops the instance, and clears a failed state so a stopped instance leaves no
    /// trace in the platform. Returns once the platform accepted the request.
    ///
    /// # Errors
    ///
    /// As [`ServiceManager::start`].
    fn stop(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError>;

    /// Restarts the instance, leaving enablement alone.
    ///
    /// # Errors
    ///
    /// As [`ServiceManager::start`].
    fn restart(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError>;

    /// The instance's state and whether it is enabled.
    ///
    /// # Errors
    ///
    /// A failure to ask the platform.
    fn state(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<InstanceState, ServiceError>;

    /// This Forge Home's instances, of one Profile or of all, with their states.
    ///
    /// # Errors
    ///
    /// A failure to ask the platform.
    fn instances(
        &self,
        home: &ForgeHome,
        profile: Option<&ProfileName>,
    ) -> Result<Vec<Instance>, ServiceError>;

    /// Writes the selected instances' logs to `out`: the last `lines` lines (the platform's
    /// default when `None`), then new ones as they come when `follow` is set.
    ///
    /// # Errors
    ///
    /// [`ServiceError::NotInit`], or a failure to read the logs.
    fn logs(
        &self,
        home: &ForgeHome,
        selection: &LogSelection,
        follow: bool,
        lines: Option<usize>,
        out: &mut dyn Write,
    ) -> Result<(), ServiceError>;

    /// What `doctor` asks of the platform.
    fn checks(&self, home: &ForgeHome) -> Checks;

    /// Every `forge-<tool>` template where this Forge Home's would be, whoever wrote it, in
    /// Tool order. Read-only; it works whether or not the service manager runs.
    ///
    /// It exists for `doctor`'s unit checks, beyond the spec's list of seam calls: a missing
    /// template for an installed Tool, one another Forge Home owns, a Foreign file `start`
    /// would refuse, and one of this Forge Home's left for a Tool with no build. The other
    /// methods each find the one template they act on themselves.
    ///
    /// # Errors
    ///
    /// A failure to read where templates live.
    fn templates(&self, home: &ForgeHome) -> Result<Vec<Template>, ServiceError>;
}

/// A Tool's service template, as [`ServiceManager::templates`] found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    /// The Tool it is for.
    pub tool: ToolName,
    /// The file.
    pub path: PathBuf,
    /// Who wrote it.
    pub owner: TemplateOwner,
}

/// Who wrote a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateOwner {
    /// forgeup, for the Forge Home asked about.
    ThisHome,
    /// forgeup, for the Forge Home named.
    OtherHome(PathBuf),
    /// Not forgeup: no ownership marker, or not a file.
    Foreign,
}

/// What [`ServiceManager::install_tool`] and [`ServiceManager::remove_tool`] left alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    /// Files that weren't forgeup's to change.
    pub left_alone: Vec<LeftAlone>,
}

/// A file the seam didn't touch because it isn't this Forge Home's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftAlone {
    /// A unit another Forge Home wrote.
    OtherHome {
        /// The unit file.
        path: PathBuf,
        /// The Forge Home its ownership marker names.
        home: PathBuf,
    },
    /// A file without forgeup's ownership marker.
    Foreign {
        /// The file.
        path: PathBuf,
    },
}

impl fmt::Display for LeftAlone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherHome { path, home } => write!(
                f,
                "{} belongs to Forge Home {}; left it alone",
                path.display(),
                home.display()
            ),
            Self::Foreign { path } => write!(
                f,
                "{} was not written by forgeup; left it alone",
                path.display()
            ),
        }
    }
}

/// A unit's run state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitState {
    /// Not running.
    Stopped,
    /// Running.
    Running,
    /// Waiting to be started again after a failure, `count` restarts so far.
    Restarting {
        /// How many times the platform restarted it.
        count: u32,
    },
    /// Stopped after exiting with `exit`, and not to be restarted.
    Failed {
        /// The main process's exit status.
        exit: i32,
    },
}

impl UnitState {
    /// Whether the instance runs: running, or waiting to be started again after a failure.
    #[must_use]
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running | Self::Restarting { .. })
    }
}

/// An instance's state and whether it is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceState {
    /// The run state.
    pub state: UnitState,
    /// Whether the instance starts with the user's service manager.
    pub enabled: bool,
}

impl InstanceState {
    /// A stopped, disabled instance: what an unknown instance is.
    pub const STOPPED: Self = Self {
        state: UnitState::Stopped,
        enabled: false,
    };
}

/// One instance of a Tool's template: a Tool in a Profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    /// The Tool.
    pub tool: ToolName,
    /// The Profile, the template's instance name.
    pub profile: ProfileName,
    /// Its state.
    pub state: InstanceState,
}

/// Whose logs [`ServiceManager::logs`] shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogSelection {
    /// One Tool in one Profile.
    Instance {
        /// The Tool.
        tool: ToolName,
        /// The Profile.
        profile: ProfileName,
    },
    /// One Tool in every Profile.
    Tool(ToolName),
    /// Every Tool in a Profile.
    Profile(ProfileName),
    /// Every instance.
    All,
}

impl LogSelection {
    /// The one Tool selected, if the selection is limited to one.
    #[must_use]
    pub fn tool(&self) -> Option<&ToolName> {
        match self {
            Self::Instance { tool, .. } | Self::Tool(tool) => Some(tool),
            Self::Profile(_) | Self::All => None,
        }
    }
}

/// What [`ServiceManager::checks`] found. `None` means it couldn't tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checks {
    /// Whether systemd is init (`/run/systemd/system` exists).
    pub systemd_is_init: bool,
    /// Whether linger is on for the user.
    pub linger: Option<bool>,
    /// Whether the user journal is persistent and readable.
    pub journal_persistent: Option<bool>,
    /// The service manager's PATH.
    pub manager_path: Option<OsString>,
}

/// Why the seam couldn't do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    /// systemd isn't init, so the Tool's daemon can't run as a service.
    NotInit {
        /// The Tool, unless the request covered several.
        tool: Option<ToolName>,
    },
    /// The unit belongs to another Forge Home.
    OtherHome {
        /// The unit.
        unit: String,
        /// The Forge Home that owns it.
        home: PathBuf,
    },
    /// The platform refused or failed.
    Failed(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInit { tool: Some(tool) } => write!(
                f,
                "systemd is not running here; run `{} daemon run` yourself",
                tool.program_name()
            ),
            Self::NotInit { tool: None } => {
                f.write_str("systemd is not running here; run `forge-<tool> daemon run` yourself")
            }
            Self::OtherHome { unit, home } => write!(
                f,
                "{unit} belongs to Forge Home {}; leaving it alone",
                home.display()
            ),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ServiceError {}
