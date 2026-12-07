//! The `forge-records` command: the CLI library for every command, and the server library for
//! `daemon run`.
use std::process::ExitCode;

#[cfg(unix)]
mod records {
    use forge_records_cli::{Build, Failure, REFUSED, Server, USAGE};
    use forge_records_server::{DaemonConfig, run_until_signalled, start_log};
    use std::{ffi::OsStr, path::PathBuf};

    /// The build this binary was compiled as.
    pub(super) fn build() -> Build {
        Build {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            commit: env!("FORGE_RECORDS_BUILD_COMMIT").to_owned(),
            // The build script allows only `true` and `false`.
            dirty: matches!(env!("FORGE_RECORDS_BUILD_DIRTY").as_bytes(), b"true"),
            protocol: forge_records_cli::PROTOCOL,
            schema: forge_records_server::SCHEMA,
        }
    }

    /// The daemon, from the server library.
    pub(super) struct Daemon(pub(super) Build);

    impl Server for Daemon {
        fn run_daemon(&self, directory: PathBuf, log: Option<&OsStr>) -> Result<(), Failure> {
            start_log(log).map_err(failure)?;
            run_until_signalled(DaemonConfig {
                directory,
                build: self.0.clone(),
            })
            .map_err(failure)
        }
    }

    /// How a daemon that could not start or run ends: a bad `FORGE_RECORDS_LOG` is a usage
    /// error, everything else an ordinary refusal.
    fn failure(error: forge_records_server::RegistrationError) -> Failure {
        let exit = if error.code == "usage" {
            USAGE
        } else {
            REFUSED
        };
        Failure::new(error.code, exit, error.message)
    }
}

#[cfg(unix)]
fn main() -> ExitCode {
    let build = records::build();
    let daemon = records::Daemon(build.clone());
    let invocation = forge_records_cli::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        limits: forge_records_cli::Limits::default(),
        build,
        server: &daemon,
    };
    let (mut stdout, mut stderr) = (std::io::stdout().lock(), std::io::stderr());
    ExitCode::from(forge_records_cli::run(invocation, &mut stdout, &mut stderr))
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("forge-records: unsupported: forge-records does not run on this platform.");
    ExitCode::from(6)
}
