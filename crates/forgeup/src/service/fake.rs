//! An in-memory [`ServiceManager`] for tests: it records calls, holds settable states and
//! returns canned logs and checks. It writes nothing to disk.
//!
//! Its model is deliberately small: `start` makes an instance enabled and running, `stop`
//! disabled and stopped, `restart` running with enablement unchanged. Tests set any other state
//! with [`FakeServiceManager::set_state`].
//! [`FakeServiceManager::fail_state`] and [`FakeServiceManager::fail_instances`] make the
//! lookups fail, for the commands that must refuse when they can't tell.

use super::{
    Checks, Installed, Instance, InstanceState, LeftAlone, LogSelection, ServiceError,
    ServiceManager, Template, TemplateOwner, UnitState,
};
use crate::{home::ForgeHome, profile::ProfileName};
use forge_tool_contract::ToolName;
use std::{cell::RefCell, collections::BTreeMap, io::Write, path::PathBuf};

/// One call the fake received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// [`ServiceManager::install_tool`].
    InstallTool(String),
    /// [`ServiceManager::remove_tool`].
    RemoveTool(String),
    /// [`ServiceManager::start`], with the Tool and Profile.
    Start(String, String),
    /// [`ServiceManager::stop`].
    Stop(String, String),
    /// [`ServiceManager::restart`].
    Restart(String, String),
    /// [`ServiceManager::logs`].
    Logs {
        /// Whose logs.
        selection: LogSelection,
        /// Whether to follow.
        follow: bool,
        /// How many lines.
        lines: Option<usize>,
    },
}

/// The in-memory fake. See the module documentation.
#[derive(Debug)]
pub struct FakeServiceManager {
    inner: RefCell<Inner>,
}

#[derive(Debug)]
struct Inner {
    calls: Vec<Call>,
    states: BTreeMap<(ToolName, ProfileName), InstanceState>,
    left_alone: Vec<LeftAlone>,
    other_home: BTreeMap<ToolName, PathBuf>,
    templates: BTreeMap<ToolName, TemplateOwner>,
    not_init: bool,
    install_failure: Option<String>,
    state_failure: Option<String>,
    instances_failure: Option<String>,
    logs: String,
    checks: Checks,
}

impl Default for FakeServiceManager {
    fn default() -> Self {
        Self {
            inner: RefCell::new(Inner {
                calls: Vec::new(),
                states: BTreeMap::new(),
                left_alone: Vec::new(),
                other_home: BTreeMap::new(),
                templates: BTreeMap::new(),
                not_init: false,
                install_failure: None,
                state_failure: None,
                instances_failure: None,
                logs: String::new(),
                checks: Checks {
                    systemd_is_init: true,
                    linger: Some(true),
                    journal_persistent: Some(true),
                    manager_path: None,
                },
            }),
        }
    }
}

impl FakeServiceManager {
    /// A fake where systemd is init, nothing runs, and logs are empty.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every call so far, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        self.inner.borrow().calls.clone()
    }

    /// Sets an instance's state.
    pub fn set_state(&self, tool: &ToolName, profile: &ProfileName, state: InstanceState) {
        self.inner
            .borrow_mut()
            .states
            .insert((tool.clone(), profile.clone()), state);
    }

    /// Makes `install_tool` and `remove_tool` report `left` as left alone.
    pub fn leave_alone(&self, left: LeftAlone) {
        self.inner.borrow_mut().left_alone.push(left);
    }

    /// Makes the Tool's template belong to Forge Home `home`: start, stop, restart and
    /// `remove_tool` refuse it, `install_tool` reports it left alone, and `templates` lists it.
    pub fn owned_by_other_home(&self, tool: &ToolName, home: PathBuf) {
        let mut inner = self.inner.borrow_mut();
        inner
            .templates
            .insert(tool.clone(), TemplateOwner::OtherHome(home.clone()));
        inner.other_home.insert(tool.clone(), home);
    }

    /// Sets what `templates` lists for the Tool, `None` for no template. `install_tool` and
    /// `remove_tool` otherwise keep this Forge Home's templates.
    pub fn set_template(&self, tool: &ToolName, owner: Option<TemplateOwner>) {
        let mut inner = self.inner.borrow_mut();
        match owner {
            Some(owner) => inner.templates.insert(tool.clone(), owner),
            None => inner.templates.remove(tool),
        };
    }

    /// Makes `install_tool` fail with `message`.
    pub fn fail_install_tool(&self, message: &str) {
        self.inner.borrow_mut().install_failure = Some(message.to_owned());
    }

    /// Makes `state` fail with `message`: the service manager can't tell how an instance is.
    pub fn fail_state(&self, message: &str) {
        self.inner.borrow_mut().state_failure = Some(message.to_owned());
    }

    /// Makes `instances` fail with `message`.
    pub fn fail_instances(&self, message: &str) {
        self.inner.borrow_mut().instances_failure = Some(message.to_owned());
    }

    /// Makes systemd not init: `check_init`, start, stop, restart and logs fail.
    pub fn not_init(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.not_init = true;
        inner.checks.systemd_is_init = false;
    }

    /// The text `logs` writes.
    pub fn set_logs(&self, logs: &str) {
        logs.clone_into(&mut self.inner.borrow_mut().logs);
    }

    /// What `checks` returns.
    pub fn set_checks(&self, checks: Checks) {
        self.inner.borrow_mut().checks = checks;
    }

    fn template_left_alone(inner: &Inner, home: &ForgeHome, tool: &ToolName) -> Vec<LeftAlone> {
        let mut left = inner.left_alone.clone();
        if let Some(other) = inner.other_home.get(tool) {
            left.push(LeftAlone::OtherHome {
                path: unit_path(home, tool),
                home: other.clone(),
            });
        }
        left
    }

    fn lifecycle(
        &self,
        call: Call,
        tool: &ToolName,
        profile: &ProfileName,
        next: impl FnOnce(InstanceState) -> InstanceState,
    ) -> Result<(), ServiceError> {
        let mut inner = self.inner.borrow_mut();
        inner.calls.push(call);
        if inner.not_init {
            return Err(ServiceError::NotInit {
                tool: Some(tool.clone()),
            });
        }
        if let Some(home) = inner.other_home.get(tool) {
            return Err(ServiceError::OtherHome {
                unit: unit_name(tool, profile),
                home: home.clone(),
            });
        }
        let key = (tool.clone(), profile.clone());
        let now = inner
            .states
            .get(&key)
            .copied()
            .unwrap_or(InstanceState::STOPPED);
        inner.states.insert(key, next(now));
        Ok(())
    }
}

/// Where the fake pretends the template is.
fn unit_path(home: &ForgeHome, tool: &ToolName) -> PathBuf {
    home.root()
        .join("fake-units")
        .join(format!("{}@.service", tool.program_name()))
}

fn unit_name(tool: &ToolName, profile: &ProfileName) -> String {
    format!("{}@{profile}.service", tool.program_name())
}

impl ServiceManager for FakeServiceManager {
    fn install_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        let mut inner = self.inner.borrow_mut();
        inner.calls.push(Call::InstallTool(tool.to_string()));
        if let Some(message) = &inner.install_failure {
            return Err(ServiceError::Failed(message.clone()));
        }
        inner
            .templates
            .entry(tool.clone())
            .or_insert(TemplateOwner::ThisHome);
        Ok(Installed {
            left_alone: Self::template_left_alone(&inner, home, tool),
        })
    }

    fn remove_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        let mut inner = self.inner.borrow_mut();
        inner.calls.push(Call::RemoveTool(tool.to_string()));
        if let Some(other) = inner.other_home.get(tool) {
            return Err(ServiceError::OtherHome {
                unit: format!("{}@.service", tool.program_name()),
                home: other.clone(),
            });
        }
        if inner.templates.get(tool) == Some(&TemplateOwner::ThisHome) {
            inner.templates.remove(tool);
        }
        Ok(Installed {
            left_alone: Self::template_left_alone(&inner, home, tool),
        })
    }

    fn check_init(&self, tool: &ToolName) -> Result<(), ServiceError> {
        if self.inner.borrow().not_init {
            Err(ServiceError::NotInit {
                tool: Some(tool.clone()),
            })
        } else {
            Ok(())
        }
    }

    fn start(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        let call = Call::Start(tool.to_string(), profile.to_string());
        self.lifecycle(call, tool, profile, |_| InstanceState {
            state: UnitState::Running,
            enabled: true,
        })
    }

    fn stop(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        let call = Call::Stop(tool.to_string(), profile.to_string());
        self.lifecycle(call, tool, profile, |_| InstanceState::STOPPED)
    }

    fn restart(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        let call = Call::Restart(tool.to_string(), profile.to_string());
        self.lifecycle(call, tool, profile, |now| InstanceState {
            state: UnitState::Running,
            enabled: now.enabled,
        })
    }

    fn state(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<InstanceState, ServiceError> {
        let inner = self.inner.borrow();
        if let Some(message) = &inner.state_failure {
            return Err(ServiceError::Failed(message.clone()));
        }
        Ok(inner
            .states
            .get(&(tool.clone(), profile.clone()))
            .copied()
            .unwrap_or(InstanceState::STOPPED))
    }

    fn instances(
        &self,
        _home: &ForgeHome,
        profile: Option<&ProfileName>,
    ) -> Result<Vec<Instance>, ServiceError> {
        let inner = self.inner.borrow();
        if let Some(message) = &inner.instances_failure {
            return Err(ServiceError::Failed(message.clone()));
        }
        Ok(inner
            .states
            .iter()
            .filter(|((_, p), _)| profile.is_none_or(|wanted| wanted == p))
            .map(|((tool, profile), state)| Instance {
                tool: tool.clone(),
                profile: profile.clone(),
                state: *state,
            })
            .collect())
    }

    fn logs(
        &self,
        _home: &ForgeHome,
        selection: &LogSelection,
        follow: bool,
        lines: Option<usize>,
        out: &mut dyn Write,
    ) -> Result<(), ServiceError> {
        let mut inner = self.inner.borrow_mut();
        inner.calls.push(Call::Logs {
            selection: selection.clone(),
            follow,
            lines,
        });
        if inner.not_init {
            return Err(ServiceError::NotInit {
                tool: selection.tool().cloned(),
            });
        }
        out.write_all(inner.logs.as_bytes())
            .map_err(|error| ServiceError::Failed(error.to_string()))
    }

    fn checks(&self, _home: &ForgeHome) -> Checks {
        self.inner.borrow().checks.clone()
    }

    fn templates(&self, home: &ForgeHome) -> Result<Vec<Template>, ServiceError> {
        Ok(self
            .inner
            .borrow()
            .templates
            .iter()
            .map(|(tool, owner)| Template {
                tool: tool.clone(),
                path: unit_path(home, tool),
                owner: owner.clone(),
            })
            .collect())
    }
}
