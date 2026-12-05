//! The process fake of the service-manager seam: it runs each instance's unit command line as a
//! child of the test, so end-to-end tests run real fixture builds without systemd.
//!
//! - `install_tool` writes the real shim through the shared writer.
//! - `start` spawns what the unit's `ExecStart` runs: the Profile's stable link with
//!   `daemon run --dir <data dir>`, and `FORGE_HOME`/`FORGE_PROFILE`. Its output goes to a log
//!   file per instance, which `logs` reads.
//! - `stop` sends SIGTERM and waits. `restart` is stop then start, enablement unchanged.
//! - `state` is `Failed{exit}` from the child's real exit status. There is no restart policy.
//!
//! Every child still running is killed when the fake is dropped.

use forge_tool_contract::ToolName;
use forgeup::{
    ForgeHome, ProfileName,
    service::{
        Checks, Installed, Instance, InstanceState, LogSelection, ServiceError, ServiceManager,
        Template, TemplateOwner, UnitState,
    },
    write_shim,
};
use rustix::process::{Pid, Signal, kill_process};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::process::ExitStatusExt,
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

/// How long `stop` waits for a child to exit after SIGTERM before killing it.
const STOP_DEADLINE: Duration = Duration::from_secs(35);

type Key = (ToolName, ProfileName);

/// The process fake. See the module documentation.
pub struct ProcessServiceManager {
    logs: TempDir,
    inner: RefCell<Inner>,
}

#[derive(Default)]
struct Inner {
    children: BTreeMap<Key, Child>,
    enabled: BTreeSet<Key>,
}

impl ProcessServiceManager {
    pub fn new() -> Self {
        Self {
            logs: tempfile::tempdir().expect("make a directory for daemon logs"),
            inner: RefCell::default(),
        }
    }

    /// Whether the instance's child is still running.
    pub fn is_running(&self, tool: &str, profile: &str) -> bool {
        let key = key(tool, profile);
        let mut inner = self.inner.borrow_mut();
        inner
            .children
            .get_mut(&key)
            .is_some_and(|child| child.try_wait().expect("try_wait").is_none())
    }

    /// The pid of the instance's child, running or not.
    pub fn pid(&self, tool: &str, profile: &str) -> Option<u32> {
        let inner = self.inner.borrow();
        inner.children.get(&key(tool, profile)).map(Child::id)
    }

    fn log_file(&self, tool: &ToolName, profile: &ProfileName) -> PathBuf {
        self.logs
            .path()
            .join(format!("{}@{profile}.log", tool.program_name()))
    }

    fn spawn(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<Child, ServiceError> {
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.log_file(tool, profile))
            .map_err(failed)?;
        let link = home.pin_link(profile, tool);
        let mut tries = 0;
        loop {
            let spawned = Command::new(&link)
                .args(["daemon", "run", "--dir"])
                .arg(home.data_dir(profile, tool))
                .env_clear()
                .env("FORGE_HOME", home.root())
                .env("FORGE_PROFILE", profile.as_str())
                .stdin(Stdio::null())
                .stdout(log.try_clone().map_err(failed)?)
                .stderr(log.try_clone().map_err(failed)?)
                .spawn();
            match spawned {
                // A parallel test's fork may hold a just-written binary open for a moment.
                Err(error) if error.kind() == ErrorKind::ExecutableFileBusy && tries < 100 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(10));
                }
                result => return result.map_err(failed),
            }
        }
    }

    /// Stops the instance's child, if it still runs: SIGTERM, then a kill at the deadline.
    fn stop_child(child: &mut Child) -> Result<(), ServiceError> {
        if child.try_wait().map_err(failed)?.is_some() {
            return Ok(());
        }
        let pid = Pid::from_raw(i32::try_from(child.id()).expect("a pid")).expect("a pid");
        kill_process(pid, Signal::TERM).map_err(failed)?;
        let deadline = Instant::now() + STOP_DEADLINE;
        while child.try_wait().map_err(failed)?.is_none() {
            if Instant::now() >= deadline {
                child.kill().map_err(failed)?;
                child.wait().map_err(failed)?;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}

impl Drop for ProcessServiceManager {
    fn drop(&mut self) {
        for child in self.inner.get_mut().children.values_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn key(tool: &str, profile: &str) -> Key {
    (
        ToolName::new(tool).expect("a Tool name"),
        ProfileName::new(profile).expect("a Profile name"),
    )
}

fn failed(error: impl std::fmt::Display) -> ServiceError {
    ServiceError::Failed(error.to_string())
}

/// The run state an exit status leaves: a clean exit (or SIGTERM's) is stopped, anything else
/// failed with its code (128 + the signal for a signal).
fn exited(status: ExitStatus) -> UnitState {
    match (status.code(), status.signal()) {
        (Some(0), _) | (None, Some(15)) => UnitState::Stopped,
        (Some(code), _) => UnitState::Failed { exit: code },
        (None, signal) => UnitState::Failed {
            exit: 128 + signal.unwrap_or(0),
        },
    }
}

impl ServiceManager for ProcessServiceManager {
    fn install_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        write_shim(home, tool).map_err(failed)?;
        Ok(Installed::default())
    }

    fn remove_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        match fs::remove_file(home.shim(tool)) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(Installed::default()),
        }
    }

    fn check_init(&self, _tool: &ToolName) -> Result<(), ServiceError> {
        Ok(())
    }

    fn start(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        let key = (tool.clone(), profile.clone());
        let mut inner = self.inner.borrow_mut();
        inner.enabled.insert(key.clone());
        if let Some(child) = inner.children.get_mut(&key)
            && child.try_wait().map_err(failed)?.is_none()
        {
            return Ok(());
        }
        let child = self.spawn(home, tool, profile)?;
        inner.children.insert(key, child);
        Ok(())
    }

    fn stop(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        let key = (tool.clone(), profile.clone());
        let mut inner = self.inner.borrow_mut();
        inner.enabled.remove(&key);
        if let Some(mut child) = inner.children.remove(&key) {
            Self::stop_child(&mut child)?;
        }
        Ok(())
    }

    fn restart(
        &self,
        home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<(), ServiceError> {
        let key = (tool.clone(), profile.clone());
        let mut inner = self.inner.borrow_mut();
        if let Some(mut child) = inner.children.remove(&key) {
            Self::stop_child(&mut child)?;
        }
        let child = self.spawn(home, tool, profile)?;
        inner.children.insert(key, child);
        Ok(())
    }

    fn state(
        &self,
        _home: &ForgeHome,
        tool: &ToolName,
        profile: &ProfileName,
    ) -> Result<InstanceState, ServiceError> {
        let key = (tool.clone(), profile.clone());
        let mut inner = self.inner.borrow_mut();
        let enabled = inner.enabled.contains(&key);
        let state = match inner.children.get_mut(&key) {
            None => UnitState::Stopped,
            Some(child) => match child.try_wait().map_err(failed)? {
                None => UnitState::Running,
                Some(status) => exited(status),
            },
        };
        Ok(InstanceState { state, enabled })
    }

    fn instances(
        &self,
        home: &ForgeHome,
        profile: Option<&ProfileName>,
    ) -> Result<Vec<Instance>, ServiceError> {
        let keys: Vec<Key> = {
            let inner = self.inner.borrow();
            inner
                .children
                .keys()
                .chain(&inner.enabled)
                .filter(|(_, p)| profile.is_none_or(|wanted| wanted == p))
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        keys.into_iter()
            .map(|(tool, profile)| {
                let state = self.state(home, &tool, &profile)?;
                Ok(Instance {
                    tool,
                    profile,
                    state,
                })
            })
            .collect()
    }

    fn logs(
        &self,
        _home: &ForgeHome,
        selection: &LogSelection,
        _follow: bool,
        lines: Option<usize>,
        out: &mut dyn Write,
    ) -> Result<(), ServiceError> {
        let LogSelection::Instance { tool, profile } = selection else {
            return Err(ServiceError::Failed(
                "the process fake only shows one instance's logs".to_owned(),
            ));
        };
        let text = match fs::read_to_string(self.log_file(tool, profile)) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            Err(error) => return Err(failed(error)),
        };
        let all: Vec<&str> = text.lines().collect();
        let shown = &all[all.len().saturating_sub(lines.unwrap_or(10))..];
        for line in shown {
            writeln!(out, "{line}").map_err(failed)?;
        }
        Ok(())
    }

    fn checks(&self, _home: &ForgeHome) -> Checks {
        Checks {
            systemd_is_init: true,
            linger: Some(true),
            journal_persistent: Some(true),
            manager_path: None,
        }
    }

    /// One template of this Forge Home per shim: the fake keeps them together.
    fn templates(&self, home: &ForgeHome) -> Result<Vec<Template>, ServiceError> {
        let entries = match fs::read_dir(home.bin_dir()) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            result => result.map_err(failed)?,
        };
        let mut templates = Vec::new();
        for entry in entries {
            let name = entry.map_err(failed)?.file_name();
            let Some(tool) = name
                .to_str()
                .and_then(|name| name.strip_prefix("forge-"))
                .and_then(|name| ToolName::new(name).ok())
            else {
                continue;
            };
            templates.push(Template {
                path: home.root().join(format!("forge-{tool}@.service")),
                tool,
                owner: TemplateOwner::ThisHome,
            });
        }
        templates.sort_by(|a, b| a.tool.cmp(&b.tool));
        Ok(templates)
    }
}
