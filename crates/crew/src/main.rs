//! The `forge-crew` command.
use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    let invocation = forge_crew::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        limits: forge_crew::Limits::default(),
        build: forge_crew::Build::current(),
    };
    let (mut stdout, mut stderr) = (std::io::stdout().lock(), std::io::stderr());
    ExitCode::from(forge_crew::run(invocation, &mut stdout, &mut stderr))
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("forge-crew: unsupported: forge-crew does not run on this platform.");
    ExitCode::from(6)
}
