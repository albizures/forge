//! The `broker` command.
use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    let invocation = broker::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        limits: broker::Limits::default(),
        build: broker::Build::current(),
    };
    let (mut stdout, mut stderr) = (std::io::stdout().lock(), std::io::stderr());
    ExitCode::from(broker::run(invocation, &mut stdout, &mut stderr))
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("unsupported: the broker does not run on this platform.");
    ExitCode::from(6)
}
