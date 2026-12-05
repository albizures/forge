//! Builds forgeup's real inputs and hands them to the command entry point.

use forgeup::{Environment, Timing, run, service::systemd::Systemd};
use std::{env, io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let environment = Environment {
        home: env::var_os("HOME").map(PathBuf::from),
        user: env::var_os("USER"),
        path: env::var_os("PATH"),
        forge_home: env::var_os("FORGE_HOME").map(PathBuf::from),
        forge_profile: env::var_os("FORGE_PROFILE"),
    };
    let service = Systemd::new(environment.home.as_deref(), environment.user.clone());
    let code = run(
        env::args_os(),
        &environment,
        &service,
        &Timing::default(),
        &mut io::stdout(),
        &mut io::stderr(),
    );
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
