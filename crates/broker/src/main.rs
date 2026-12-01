//! The `broker` command.
use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    use std::io::{IsTerminal, Read};

    // A terminal gives no text, so a command that wants some says so instead of waiting for it.
    let stdin: Box<dyn Read> = if std::io::stdin().is_terminal() {
        Box::new(std::io::empty())
    } else {
        Box::new(std::io::stdin())
    };
    let invocation = broker::Invocation {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        directory: std::env::current_dir().ok(),
        stdin,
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
