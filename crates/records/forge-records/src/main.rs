//! The `forge-records` command: the CLI library for every command, and the server library for
//! `daemon run`.
use std::process::ExitCode;

#[cfg(unix)]
mod records {
    use forge_records_cli::{Build, Failure, NEEDS_OPERATOR, REFUSED, Restored, Server, USAGE};
    use forge_records_server::{
        DaemonConfig, Restored as Found, needs_operator, run_until_signalled, start_log,
    };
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

        fn restore(&self, directory: PathBuf) -> Result<Restored, Failure> {
            // A store it refuses is the Operator's to look at, but a supervisor never runs a
            // restore: every failure is an ordinary one.
            let found = forge_records_server::restore(&directory)
                .map_err(|error| Failure::refused(error.code, error.message))?;
            Ok(match found {
                Found::NoDatabase => Restored::NoDatabase,
                Found::Openable(schema) => Restored::Openable(schema),
                Found::Replaced {
                    schema,
                    backup,
                    set_aside,
                } => Restored::Replaced {
                    schema,
                    backup,
                    set_aside,
                },
            })
        }
    }

    /// How a daemon that could not start or run ends: a refused store or a failed migration
    /// needs the Operator, a bad `FORGE_RECORDS_LOG` is a usage error, and everything else is an
    /// ordinary refusal that a restart may get past.
    fn failure(error: forge_records_server::RegistrationError) -> Failure {
        let exit = if needs_operator(&error) {
            NEEDS_OPERATOR
        } else if error.code == "usage" {
            USAGE
        } else {
            REFUSED
        };
        Failure::new(error.code, exit, error.message)
    }

    // Schema 1 has no migration steps, so no built binary can fail a migration yet: this checks
    // the exit it would get. The refused stores' exit 8 is checked on the built binary.
    #[cfg(test)]
    mod tests {
        use super::failure;
        use forge_records_server::{MIGRATION_FAILED, REFUSED, RegistrationError};

        fn exit(code: &'static str) -> u8 {
            failure(RegistrationError::new(code, "why")).exit_code
        }

        #[test]
        fn a_failed_migration_and_every_refused_store_need_the_operator() {
            for code in REFUSED.into_iter().chain([MIGRATION_FAILED]) {
                assert_eq!(exit(code), 8, "{code}");
            }
            for (code, exit_code) in [("storage", 1), ("refused", 1), ("usage", 2)] {
                assert_eq!(exit(code), exit_code, "{code}");
            }
        }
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
