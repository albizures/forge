//! The `broker` command.
use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    use std::{
        io::{IsTerminal, Read},
        os::fd::AsFd,
    };

    // A terminal gives no text, so a command that wants some says so instead of waiting for it.
    let stdin: Box<dyn Read> = if std::io::stdin().is_terminal() {
        Box::new(std::io::empty())
    } else {
        Box::new(std::io::stdin())
    };
    let invocation = forge_broker::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        stdin,
        // Only `notices --wait` looks at it, and goes on without.
        output: std::io::stdout().as_fd().try_clone_to_owned().ok(),
        limits: forge_broker::Limits::default(),
        build: forge_broker::Build::current(),
    };
    let (mut stdout, mut stderr) = (std::io::stdout().lock(), std::io::stderr());
    ExitCode::from(forge_broker::run(invocation, &mut stdout, &mut stderr))
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("unsupported: the broker does not run on this platform.");
    ExitCode::from(6)
}
