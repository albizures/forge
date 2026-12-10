//! The commands, as agents and the Operator run them.
//!
//! Output convention, shared by every command: with `--json` a success prints one JSON object on
//! standard output. A failure prints `forge-crew: <failure-word>: <message>`, and maybe a
//! `hint:` line, on standard error, and with `--json` also `{"error":{"word":…,"message":…}}` on
//! standard output.
mod contract;
mod daemon;
#[cfg(test)]
mod documents;
mod identity;
mod logs;
mod show;
mod start;
mod stop;

use crate::{
    build::Build,
    client::Client,
    failure::{Failure, Word},
    launcher,
    limits::Limits,
    paths::Env,
};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, error::ErrorKind};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The program's name, as every piece of advice names it.
const PROGRAM: &str = "forge-crew";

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
    /// Which build to be. The binary is always its own build.
    pub build: Build,
}

#[derive(Parser)]
#[command(
    name = "forge-crew",
    about = "Starts and stops coding agents in a Place when a Caller asks, and issues each one an Identity Token.",
    arg_required_else_help = false
)]
struct Cli {
    /// Print the result, or the failure, as one JSON object on standard output
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

/// What `start --help` warns of after its options.
const START_WARNING: &str = "Permissions: start can widen permissions and multiply Agents, so \
keep it off permission allowlists. Give an Agent no wider a permission mode than your own unless \
your user said so. Native flags are stored and shown, and stay in shell history: put no secret in \
them.";

#[derive(Subcommand)]
enum Command {
    /// Start one Agent in a Place. It can widen permissions and multiply Agents: keep it off
    /// permission allowlists
    #[command(after_long_help = START_WARNING)]
    Start(start::Args),
    /// Bring up a Roster: start each entry whose Label is not Running
    Up(start::up::Args),
    /// Stop a Running Agent: end its process. Its Principal stays
    Stop(stop::Args),
    /// Show one Start: its Principal, Caller, Place, State and reason
    Show(show::ShowArgs),
    /// List the Running Agents crew started
    Agents(show::AgentsArgs),
    /// Print a headless Start's output
    Logs(logs::Args),
    /// Show crew's public key, or replace its signing key
    Identity(identity::Args),
    /// Run the daemon, or show which one runs
    Daemon(daemon::Args),
    /// The Tool Contract's commands, for forgeup
    Contract(contract::Args),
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
    json: bool,
    stdout: &'a mut dyn Write,
}

impl Caller<'_> {
    fn client(&self) -> Result<Client, Failure> {
        Client::new(self.env, self.limits, self.build)
    }

    /// A path given on the command line: a relative one is inside the working directory.
    fn absolute(&self, path: &Path) -> Result<PathBuf, Failure> {
        self.directory
            .as_ref()
            .map(|current| current.join(path))
            .or_else(|| path.is_absolute().then(|| path.to_owned()))
            .ok_or_else(|| Failure::refused("the current directory cannot be read."))
    }

    /// Prints a result: as JSON with `--json`, else as text for people.
    fn show(
        &mut self,
        json: &impl Serialize,
        human: impl FnOnce() -> String,
    ) -> Result<(), Stopped> {
        if self.json {
            let json =
                serde_json::to_string(json).map_err(|error| Stopped::Output(error.into()))?;
            writeln!(self.stdout, "{json}")?;
        } else {
            write!(self.stdout, "{}", human())?;
        }
        Ok(())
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
    // Run through a link named after a Kind, this is crew's launcher, which only returns when it
    // could not run the Kind.
    if let Some(kind) = args.first().and_then(|program| launcher::kind_of(program)) {
        return match launcher::run(kind, &args[1..], &env) {
            Ok(code) => code,
            Err(failure) => {
                // Its standard error is the Start's log.
                let _ = writeln!(stderr, "{PROGRAM}: {failure}");
                failure.word.exit_code()
            }
        };
    }
    let json = asks_for_json(&args);
    let stopped = match parse(args, &build) {
        Ok(cli) => {
            let mut caller = Caller {
                env: &env,
                directory,
                limits,
                build: &build,
                json: cli.json,
                stdout: &mut *stdout,
            };
            let done = match cli.command {
                Command::Start(args) => start::run(&args, &mut caller),
                Command::Up(args) => start::up::run(&args, &mut caller),
                Command::Stop(args) => stop::run(args, &mut caller),
                Command::Show(args) => show::run_show(args, &mut caller),
                Command::Agents(args) => show::run_agents(&args, &mut caller),
                Command::Logs(args) => logs::run(args, &mut caller),
                Command::Identity(args) => identity::run(args, &mut caller),
                Command::Daemon(args) => daemon::run(args, &mut caller),
                Command::Contract(args) => contract::run(args, &mut caller),
            };
            match done {
                Ok(()) => stdout.flush().map_err(Stopped::from),
                Err(_) => done,
            }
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
    if json {
        let error = json!({"error": {"word": failure.word, "message": failure.message}});
        // Standard error below says the same.
        let _ = writeln!(stdout, "{error}").and_then(|()| stdout.flush());
    }
    // Nowhere is left to report that standard error cannot be written; the exit code remains.
    let _ = writeln!(stderr, "{PROGRAM}: {failure}");
    failure.word.exit_code()
}

/// Whether `--json` is among the arguments, even ones that do not parse.
fn asks_for_json(args: &[OsString]) -> bool {
    args.iter()
        .skip(1)
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--json")
}

/// Arguments that are no command to run.
enum Unparsed {
    /// Help or the version, which was asked for.
    Printed(String),
    Usage(Failure),
}

fn parse(args: Vec<OsString>, build: &Build) -> Result<Cli, Unparsed> {
    let parsed = Cli::command()
        .version(build.to_string())
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    parsed.map_err(|error| match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => Unparsed::Printed(error.to_string()),
        _ => {
            let text = error.to_string();
            let text = text.strip_prefix("error: ").unwrap_or(&text);
            Unparsed::Usage(Failure::new(Word::Usage, text.trim_end()))
        }
    })
}
