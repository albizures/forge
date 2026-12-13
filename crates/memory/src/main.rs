//! The `forge-memory` command.
use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    let invocation = forge_memory::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        stdin: Box::new(std::io::stdin()),
        limits: forge_memory::Limits::default(),
        build: forge_memory::Build::current(),
    };
    let (mut stdout, mut stderr) = (std::io::stdout().lock(), std::io::stderr());
    ExitCode::from(forge_memory::run(invocation, &mut stdout, &mut stderr))
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("forge-memory: unsupported: forge-memory does not run on this platform.");
    ExitCode::from(6)
}
