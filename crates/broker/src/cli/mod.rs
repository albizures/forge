//! The commands, as agents and the Operator run them.
mod block;
mod contract;
mod daemon;
#[cfg(test)]
mod documents;
mod guide;
mod inbox;
mod notices;
mod participants;
mod read;
mod register;
mod reply;
mod retire;
mod send;
mod text;
mod trust;
mod wait;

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
    io::{self, Read, Write},
    os::fd::OwnedFd,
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
    /// Where a command's text comes from, unless it names a file.
    pub stdin: Box<dyn Read>,
    /// The file that standard output is, if it is one of the process's own, to see when nobody reads
    /// it any more.
    pub output: Option<OwnedFd>,
    /// Time limits. The binary always uses the defaults.
    pub limits: Limits,
    /// Which broker to be. The binary is always its own build.
    pub build: Build,
}

#[derive(Parser)]
#[command(
    name = "forge-broker",
    about = "Carries Messages between coding agents on this machine. Agents: run forge-broker guide first.",
    arg_required_else_help = false
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print how to use the broker, for agents
    Guide(guide::Args),
    /// Give this Session a Name others can write to
    Register(register::Args),
    /// Send a Message; its text goes on standard input
    Send(send::Args),
    /// List what is unread, owed and awaited; marks nothing read
    Inbox(inbox::Args),
    /// Print unread Messages and mark them read
    Read(read::Args),
    /// Answer a Request, once; the text goes on standard input
    Reply(reply::Args),
    /// Block until mail, a Reply or a problem; marks nothing read
    Wait(wait::Args),
    /// For harness adapters: give a Session Notice of its mail, once (you want inbox or wait)
    ///
    /// This is for harness adapters, such as the Claude Code plugin and the pi extension, which hand
    /// the Notice to the Session they run in. Agents: use forge-broker inbox and forge-broker wait
    /// instead. An agent that runs this uses up its own Notices.
    ///
    /// Prints the Notice that is due and exits 0, or prints nothing and exits 3. Marks nothing read.
    /// With --wait it blocks until one is due, also while the session is not registered or no daemon
    /// runs. It prints nothing and exits 3 after --timeout, and 4 if a newer call for the session, or
    /// one with --stop, ends it.
    ///
    /// On a failure it exits 2 for wrong arguments; 5 if the session is not registered or acts as
    /// nobody any more, which --wait waits out, or if its Identity Token is refused; 6 if no daemon
    /// answers, which --wait waits out too, or if the daemon speaks another protocol, of which
    /// --wait waits out an older one; and 7 if the output could not be written or, with --wait, if
    /// nobody reads it any more.
    Notices(notices::Args),
    /// List Participants
    Participants(participants::Args),
    /// Manage the Issuers whose Identity Tokens broker accepts (Operator only)
    Trust(trust::Args),
    /// Refuse a Principal's Identity Tokens without Retiring its Participant (Operator only)
    Block(block::Args),
    /// Retire the Participant that holds a Name, which frees it (Operator only)
    Retire(retire::Args),
    /// Run the daemon
    Daemon(daemon::Args),
    /// The Tool Contract's commands, for forgeup
    Contract(contract::Args),
}

/// Rows a list shows before it only counts the rest.
const ROWS: usize = 20;

/// Why a command stopped early.
enum Stopped {
    Failure(Failure),
    /// It printed its result, which is not plain success and exits so.
    Printed(u8),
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
    stdin: Box<dyn Read>,
    output: Option<OwnedFd>,
    limits: Limits,
    build: &'a Build,
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
}

impl Caller<'_> {
    fn client(&self) -> Result<Client, Failure> {
        self.client_with(self.limits)
    }

    fn client_with(&self, limits: Limits) -> Result<Client, Failure> {
        Client::new(self.env, limits, self.build)
    }

    /// Says what went wrong without keeping the command from its result.
    fn note(&mut self, what: &str, failure: &Failure) {
        // Nowhere is left to report that standard error cannot be written.
        let _ = writeln!(self.stderr, "note: {what}\n{failure}");
    }

    /// A directory given with `--dir`: a relative one is inside the working directory.
    fn absolute(&self, directory: PathBuf) -> Result<PathBuf, Failure> {
        self.directory
            .as_ref()
            .map(|current| current.join(&directory))
            .or_else(|| directory.is_absolute().then_some(directory))
            .ok_or_else(|| Failure::refused("the current directory cannot be read."))
    }
}

/// Runs one command and returns its exit code.
pub fn run(invocation: Invocation, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let Invocation {
        args,
        env,
        directory,
        stdin,
        output,
        limits,
        build,
    } = invocation;
    let stopped = match parse(args, &build) {
        Ok(command) => {
            let mut caller = Caller {
                env: &env,
                directory,
                stdin,
                output,
                limits,
                build: &build,
                stdout: &mut *stdout,
                stderr: &mut *stderr,
            };
            let done = match command {
                Command::Guide(args) => guide::run(&args, &mut caller),
                Command::Register(args) => register::run(args, &mut caller),
                Command::Send(args) => send::run(args, &mut caller),
                Command::Inbox(args) => inbox::run(&args, &mut caller),
                Command::Read(args) => read::run(args, &mut caller),
                Command::Reply(args) => reply::run(&args, &mut caller),
                Command::Wait(args) => wait::run(&args, &mut caller),
                Command::Notices(args) => notices::run(args, &mut caller),
                Command::Participants(args) => participants::run(args, &mut caller),
                Command::Trust(args) => trust::run(args, &mut caller),
                Command::Block(args) => block::run(args, &mut caller),
                Command::Retire(args) => retire::run(args, &mut caller),
                Command::Daemon(args) => daemon::run(args, &mut caller),
                Command::Contract(args) => contract::run(args, &mut caller),
            };
            match done {
                Ok(()) | Err(Stopped::Printed(_)) => {
                    stdout.flush().map_err(Stopped::from).and(done)
                }
                Err(Stopped::Failure(_) | Stopped::Output(_)) => done,
            }
        }
        Err(Unparsed::Printed(text)) => write!(stdout, "{text}")
            .and_then(|()| stdout.flush())
            .map_err(Stopped::Output),
        Err(Unparsed::Usage(failure)) => Err(failure.into()),
    };
    let failure = match stopped {
        Ok(()) => return 0,
        Err(Stopped::Printed(code)) => return code,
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
