//! The `forge-workspaces` command.
use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    let invocation = forge_workspaces::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        limits: forge_workspaces::Limits::default(),
        build: forge_workspaces::Build::current(),
    };
    let (mut stdout, mut stderr) = (std::io::stdout().lock(), std::io::stderr());
    ExitCode::from(forge_workspaces::run(invocation, &mut stdout, &mut stderr))
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("forge-workspaces: unsupported: forge-workspaces does not run on this platform.");
    ExitCode::from(6)
}
