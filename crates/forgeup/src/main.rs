//! Builds forgeup's real inputs and hands them to the command entry point.

use forge_tool_contract::ToolName;
use forgeup::{
    Environment, ForgeHome, ProfileName, Timing, run,
    service::{
        Checks, Installed, Instance, InstanceState, LogSelection, ServiceError, ServiceManager,
    },
    write_shim,
};
use std::{env, io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let environment = Environment {
        home: env::var_os("HOME").map(PathBuf::from),
        user: env::var_os("USER"),
        path: env::var_os("PATH"),
        forge_home: env::var_os("FORGE_HOME").map(PathBuf::from),
        forge_profile: env::var_os("FORGE_PROFILE"),
    };
    let code = run(
        env::args_os(),
        &environment,
        &ShimsOnly,
        &Timing::default(),
        &mut io::stdout(),
        &mut io::stderr(),
    );
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Stands in for the systemd implementation of the seam until it lands: writes shims, and
/// refuses every service request.
struct ShimsOnly;

fn unavailable() -> ServiceError {
    ServiceError::Failed("this forgeup has no service manager yet".to_owned())
}

impl ServiceManager for ShimsOnly {
    fn install_tool(&self, home: &ForgeHome, tool: &ToolName) -> Result<Installed, ServiceError> {
        write_shim(home, tool).map_err(|error| {
            ServiceError::Failed(format!("could not write the {tool} shim: {error}"))
        })?;
        Ok(Installed::default())
    }

    fn remove_tool(&self, _: &ForgeHome, _: &ToolName) -> Result<Installed, ServiceError> {
        Err(unavailable())
    }

    fn start(&self, _: &ForgeHome, _: &ToolName, _: &ProfileName) -> Result<(), ServiceError> {
        Err(unavailable())
    }

    fn stop(&self, _: &ForgeHome, _: &ToolName, _: &ProfileName) -> Result<(), ServiceError> {
        Err(unavailable())
    }

    fn restart(&self, _: &ForgeHome, _: &ToolName, _: &ProfileName) -> Result<(), ServiceError> {
        Err(unavailable())
    }

    fn state(
        &self,
        _: &ForgeHome,
        _: &ToolName,
        _: &ProfileName,
    ) -> Result<InstanceState, ServiceError> {
        Ok(InstanceState::STOPPED)
    }

    fn instances(
        &self,
        _: &ForgeHome,
        _: Option<&ProfileName>,
    ) -> Result<Vec<Instance>, ServiceError> {
        Ok(Vec::new())
    }

    fn logs(
        &self,
        _: &ForgeHome,
        _: &LogSelection,
        _: bool,
        _: Option<usize>,
        _: &mut dyn io::Write,
    ) -> Result<(), ServiceError> {
        Err(unavailable())
    }

    fn checks(&self, _: &ForgeHome) -> Checks {
        Checks {
            systemd_is_init: false,
            linger: None,
            journal_persistent: None,
            manager_path: None,
        }
    }
}
