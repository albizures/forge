//! Running `systemctl`, always for the user's own service manager.
use super::UNIT;
use crate::{
    failure::Failure,
    paths::{Env, printable},
};
use std::{
    ffi::OsStr,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;

pub(crate) struct Systemctl<'a> {
    program: PathBuf,
    env: &'a Env,
    limit: Duration,
}

impl<'a> Systemctl<'a> {
    /// Finds it on the caller's own PATH. Leaving that to the system would fall back to a default
    /// PATH if there is none, and reach a service manager the caller did not name.
    pub(crate) fn find(env: &'a Env, limit: Duration) -> Result<Self, Failure> {
        let program = env
            .get(OsStr::new("PATH"))
            .into_iter()
            .flat_map(std::env::split_paths)
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join("systemctl"))
            .find(|program| executable(program))
            .ok_or_else(|| {
                Failure::refused("systemctl is not on the PATH. Nothing was changed.")
            })?;
        Ok(Self {
            program,
            env,
            limit,
        })
    }

    /// Makes the service manager read the unit, start it at boot and start it now.
    pub(super) fn enable(&self) -> Result<(), String> {
        self.run(&["daemon-reload"])?;
        self.run(&["enable", "--now", UNIT])
    }

    /// Returns once the old daemon has stopped and a new process runs.
    pub(crate) fn restart(&self) -> Result<(), String> {
        self.run(&["restart", UNIT])
    }

    /// Runs it, and says what failed.
    fn run(&self, args: &[&str]) -> Result<(), String> {
        let shown = format!("systemctl --user {}", args.join(" "));
        let mut command = Command::new(&self.program);
        command
            .arg("--user")
            .args(args)
            .env_clear()
            .envs(self.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let finished = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map(|runtime| {
                runtime.block_on(async { tokio::time::timeout(self.limit, command.output()).await })
            });
        match finished {
            Err(error) | Ok(Ok(Err(error))) => Err(format!("{shown} could not run ({error})")),
            Ok(Err(_)) => Err(format!("{shown} did not finish within {:?}", self.limit)),
            Ok(Ok(Ok(output))) if output.status.success() => Ok(()),
            Ok(Ok(Ok(output))) => {
                let said = String::from_utf8_lossy(&output.stderr);
                let said: Vec<&str> = said.split_whitespace().collect();
                let said = if said.is_empty() {
                    String::new()
                } else {
                    format!(": {}", printable(&said.join(" ")))
                };
                Err(format!("{shown} failed ({}{said})", output.status))
            }
        }
    }
}

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}
