//! The commands, as agents and the Operator run them.
mod agents;
mod daemon;
mod register;

use crate::{
    build::Build,
    client::Client,
    failure::{Failure, Word},
    limits::Limits,
    paths::Env,
};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, error::ErrorKind};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
};

/// Everything a command takes from the process that runs it.
pub struct Invocation {
    /// The program's name and its arguments.
    pub args: Vec<OsString>,
    /// The environment.
    pub env: BTreeMap<OsString, OsString>,
    /// The working directory, if there is one.
    pub directory: Option<PathBuf>,
    /// Time limits. The binary always uses the defaults.
    pub limits: Limits,
    /// Which broker to be. The binary is always its own build.
    pub build: Build,
}

#[derive(Parser)]
#[command(
    name = "broker",
    about = "Carries Messages between coding agents on this machine",
    arg_required_else_help = false
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Give this Session a Name others can write to
    Register(register::Args),
    /// List Agents
    Agents(agents::Args),
    /// Run the daemon
    Daemon(daemon::Args),
}

/// Why a command stopped early.
enum Stopped {
    Failure(Failure),
    /// Its output could not be written.
    Output(io::Error),
}

impl From<Failure> for Stopped {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        Self::Output(error)
    }
}

/// What a running command needs from its caller.
struct Caller<'a> {
    env: &'a Env,
    directory: Option<PathBuf>,
    limits: Limits,
    build: &'a Build,
    stdout: &'a mut dyn Write,
}

impl Caller<'_> {
    fn client(&self) -> Result<Client, Failure> {
        self.client_with(self.limits)
    }

    fn client_with(&self, limits: Limits) -> Result<Client, Failure> {
        Client::new(self.env, limits, self.build)
    }
}

/// Runs one command and returns its exit code.
pub fn run(invocation: Invocation, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let Invocation {
        args,
        env,
        directory,
        limits,
        build,
    } = invocation;
    let stopped = match parse(args, &build) {
        Ok(command) => {
            let mut caller = Caller {
                env: &env,
                directory,
                limits,
                build: &build,
                stdout: &mut *stdout,
            };
            let done = match command {
                Command::Register(args) => register::run(args, &mut caller),
                Command::Agents(args) => agents::run(args, &mut caller),
                Command::Daemon(args) => daemon::run(args, &mut caller),
            };
            done.and_then(|()| Ok(stdout.flush()?))
        }
        Err(Unparsed::Printed(text)) => write!(stdout, "{text}")
            .and_then(|()| stdout.flush())
            .map_err(Stopped::Output),
        Err(Unparsed::Usage(failure)) => Err(failure.into()),
    };
    let failure = match stopped {
        Ok(()) => return 0,
        Err(Stopped::Failure(failure)) => failure,
        Err(Stopped::Output(error)) => Failure::new(
            Word::Unknown,
            format!("the output could not be written ({error})."),
        ),
    };
    // Nowhere is left to report that standard error cannot be written; the exit code remains.
    let _ = writeln!(stderr, "{failure}");
    failure.word.exit_code()
}

/// Arguments that are no command to run.
enum Unparsed {
    /// Help or the version, which was asked for.
    Printed(String),
    Usage(Failure),
}

fn parse(args: Vec<OsString>, build: &Build) -> Result<Command, Unparsed> {
    let parsed = Cli::command()
        .version(build.to_string())
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    match parsed {
        Ok(cli) => Ok(cli.command),
        Err(error) => Err(match error.kind() {
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                Unparsed::Printed(error.to_string())
            }
            _ => {
                let text = error.to_string();
                let text = text.strip_prefix("error: ").unwrap_or(&text);
                Unparsed::Usage(Failure::new(Word::Usage, text.trim_end()))
            }
        }),
    }
}
