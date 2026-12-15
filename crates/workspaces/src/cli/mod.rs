//! The commands, as agents and the Operator run them.
//!
//! Output convention, shared by every command: with `--json` a success prints one JSON object on
//! standard output. A failure prints `forge-workspaces: <failure-word>: <message>`, and maybe a
//! `hint:` line, on standard error, and with `--json` also `{"error":{"word":…,"message":…}}` on
//! standard output.
mod contract;
mod daemon;
#[cfg(test)]
mod documents;
mod here;
mod project;
mod root_link;
mod setup_hook;
mod workspace;
mod worktree;

use crate::{
    build::Build,
    client::Client,
    failure::{Failure, Word},
    limits::Limits,
    paths::Env,
    wire::scope::Scope,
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
const PROGRAM: &str = "forge-workspaces";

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
    name = "forge-workspaces",
    about = "Registers Workspaces on this machine, and the Projects and Managed Worktrees in them.",
    arg_required_else_help = false
)]
struct Cli {
    /// Print the result, or the failure, as one JSON object on standard output
    #[arg(long, global = true)]
    json: bool,
    /// Select this Workspace. Inside a Workspace Root only its own Workspace can be named. Outside
    /// every root, a Project that only one Workspace has needs none
    #[arg(long, global = true, value_name = "WORKSPACE-ID")]
    workspace: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Register, list, move and remove Workspaces
    Workspace(workspace::Args),
    /// Register, list, inspect, edit, move and remove the Projects of a Workspace
    Project(project::Args),
    /// Create, recover, inspect, list and remove the Managed Worktrees of Projects
    Worktree(worktree::Args),
    /// Check and make the Root Links at the Workspace Root, from its Source Repository's Root Link
    /// List
    RootLink(root_link::Args),
    /// Show which Workspace, and which Project and Managed Worktree in it, the current directory
    /// is in
    Here,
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
    /// `--workspace`, as given.
    workspace: Option<String>,
    stdout: &'a mut dyn Write,
    /// Where a Setup Hook's output goes, besides the failure printed at the end.
    stderr: &'a mut dyn Write,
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

    /// The working directory.
    fn current(&self) -> Result<PathBuf, Failure> {
        self.absolute(Path::new("."))
    }

    /// Where the command runs, which selects its Workspace: the canonical working directory, so
    /// that a shell inside a link selects as the real path does, and `--workspace`.
    fn scope(&self) -> Result<Scope, Failure> {
        let current = self.current()?;
        let cwd = std::fs::canonicalize(&current).map_err(|error| {
            Failure::refused(format!(
                "the current directory {} cannot be resolved ({error}).",
                crate::paths::printable(&current.to_string_lossy())
            ))
        })?;
        Ok(Scope {
            cwd: text(&cwd)?,
            workspace: self.workspace.clone(),
        })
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

/// A path as text, which is all the wire carries.
fn text(path: &Path) -> Result<String, Failure> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        Failure::new(
            Word::InvalidPath,
            format!(
                "{} is not UTF-8.",
                crate::paths::printable(&path.to_string_lossy())
            ),
        )
    })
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
    let json = asks_for_json(&args);
    let stopped = match parse(args, &build) {
        Ok(cli) => {
            let mut caller = Caller {
                env: &env,
                directory,
                limits,
                build: &build,
                json: cli.json,
                workspace: cli.workspace,
                stdout: &mut *stdout,
                stderr: &mut *stderr,
            };
            let done = match cli.command {
                Command::Workspace(args) => workspace::run(args, &mut caller),
                Command::Project(args) => project::run(args, &mut caller),
                Command::Worktree(args) => worktree::run(args, &mut caller),
                Command::RootLink(args) => root_link::run(&args, &mut caller),
                Command::Here => here::run(&mut caller),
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
