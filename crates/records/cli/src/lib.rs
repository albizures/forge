//! The forge-records CLI: parses commands, calls the daemon through the typed contract over its
//! Unix socket, and shows the answers. It never starts the daemon and never opens the store.
//!
//! Output convention, shared by every command: with `--json` a success prints one JSON object on
//! standard output. A failure prints `forge-records: <failure-word>: <message>`, and maybe a
//! `hint:` line, on standard error, and with `--json` also `{"error":{"word":…,"message":…}}` on
//! standard output.
#![cfg(unix)]

mod client;
mod commands;
mod daemon;
mod failure;
mod limits;
mod marker;
mod paths;
mod record_selection;
mod requests;
mod selection;

pub use client::Client;
pub use daemon::{Restored, Server};
pub use failure::{Failure, NEEDS_OPERATOR, REFUSED, UNAVAILABLE, UNKNOWN, USAGE};
pub use forge_records_rpc::{Build, PROTOCOL};
pub use limits::Limits;

use clap::{
    CommandFactory, FromArgMatches,
    error::{ContextKind, ContextValue, ErrorKind},
};
use commands::{Cli, Command};
use paths::Env;
use record_selection::RecordEndpoint;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
};
use tokio::runtime::Runtime;

/// The program's name, as every piece of advice names it.
const PROGRAM: &str = "forge-records";

/// Everything a command takes from the process that runs it.
pub struct Invocation<'a> {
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
    /// Runs the daemon for `daemon run`.
    pub server: &'a dyn Server,
}

/// What a running command needs from its caller.
pub(crate) struct Caller<'a> {
    env: &'a Env,
    directory: Option<PathBuf>,
    limits: Limits,
    build: &'a Build,
    server: &'a dyn Server,
    json: bool,
    /// `--workspace`, as given.
    workspace: Option<String>,
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
}

impl Caller<'_> {
    fn client(&self) -> Result<Client, Failure> {
        Client::new(self.env, self.limits, self.build)
    }

    /// The client for a command that names a Record, a Check or a Finding by id, which is enough:
    /// it takes no `--workspace` and reads no marker.
    fn by_id(&self) -> Result<Client, Failure> {
        if self.workspace.is_some() {
            return Err(Failure::usage(
                "this command takes no --workspace: it names a Record, Check or Finding by its id, which is enough from any folder.",
            ));
        }
        self.client()
    }

    /// Chooses the Workspace for a command naming `projects`, each a Project Reference or a
    /// bare Slug.
    fn select(&self, projects: &[&str]) -> Result<selection::Selected, Failure> {
        selection::select(
            self.workspace.as_deref(),
            projects,
            self.directory.as_deref(),
        )
    }

    /// Where calls in the chosen Workspace go, for a command naming no Project.
    fn endpoint(&self) -> Result<RecordEndpoint, Failure> {
        self.endpoint_for::<&str>(&[])
    }

    /// Where calls in the chosen Workspace go, for a command naming `projects`.
    fn endpoint_for<S: AsRef<str>>(&self, projects: &[S]) -> Result<RecordEndpoint, Failure> {
        let projects: Vec<&str> = projects.iter().map(AsRef::as_ref).collect();
        let workspace = self.select(&projects)?.workspace;
        Ok(RecordEndpoint {
            client: self.client()?,
            workspace,
        })
    }

    /// A path given on the command line: a relative one is inside the working directory.
    fn absolute(&self, path: &Path) -> Result<PathBuf, Failure> {
        self.directory
            .as_ref()
            .map(|current| current.join(path))
            .or_else(|| path.is_absolute().then(|| path.to_owned()))
            .ok_or_else(|| {
                Failure::refused("invalid-folder", "the current directory cannot be read.")
            })
    }

    /// Prints a result: as JSON with `--json`, else as text for people.
    fn show(
        &mut self,
        json: &impl Serialize,
        human: impl FnOnce() -> String,
    ) -> Result<(), Failure> {
        if self.json {
            let json =
                serde_json::to_string(json).map_err(|error| Failure::unknown(error.to_string()))?;
            self.line(&json)
        } else {
            let human = human();
            if human.is_empty() {
                Ok(())
            } else {
                self.line(&human)
            }
        }
    }

    /// Prints one line on standard output.
    fn line(&mut self, line: &str) -> Result<(), Failure> {
        writeln!(self.stdout, "{line}").map_err(|error| unwritable(&error))
    }

    /// Prints a line beside the result: on standard error with `--json`, which keeps standard
    /// output one JSON object.
    fn notice(&mut self, line: &str) -> Result<(), Failure> {
        if self.json {
            writeln!(self.stderr, "{line}").map_err(|error| unwritable(&error))
        } else {
            self.line(line)
        }
    }
}

fn unwritable(error: &std::io::Error) -> Failure {
    Failure::unknown(format!("the output could not be written ({error})."))
}

/// The runtime a command's calls run on.
pub(crate) fn runtime() -> Result<Runtime, Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Failure::unknown(error.to_string()))
}

/// Runs one command and returns its exit code.
pub fn run(invocation: Invocation<'_>, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let Invocation {
        args,
        env,
        directory,
        limits,
        build,
        server,
    } = invocation;
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let json = asks_for_json(&args);
    let args = commands::normalize_comment_delete(args);
    let done = match parse(args, &build) {
        Ok(Parsed::Command(cli)) => {
            let mut caller = Caller {
                env: &env,
                directory,
                limits,
                build: &build,
                server,
                json: cli.json,
                workspace: cli.workspace,
                stdout: &mut *stdout,
                stderr: &mut *stderr,
            };
            match cli.command {
                Command::Daemon(args) => daemon::run(args, &mut caller),
                Command::Contract(args) => daemon::contract(&args, &mut caller),
                command => runtime()
                    .and_then(|runtime| runtime.block_on(commands::run(command, &mut caller))),
            }
        }
        Ok(Parsed::Printed(text)) => write!(stdout, "{text}").map_err(|error| unwritable(&error)),
        Err(failure) => Err(failure),
    };
    let done = done.and_then(|()| stdout.flush().map_err(|error| unwritable(&error)));
    let Err(failure) = done else {
        return 0;
    };
    if json {
        /// The failure as `--json` prints it: the word first, then the message.
        #[derive(Serialize)]
        struct Printed<'a> {
            error: &'a Failure,
        }
        if let Ok(error) = serde_json::to_string(&Printed { error: &failure }) {
            // Standard error below says the same.
            let _ = writeln!(stdout, "{error}").and_then(|()| stdout.flush());
        }
    }
    // Nowhere is left to report that standard error cannot be written; the exit code remains.
    let _ = writeln!(stderr, "{PROGRAM}: {failure}");
    failure.exit_code
}

/// Whether `--json` is among the arguments, even ones that do not parse.
fn asks_for_json(args: &[String]) -> bool {
    args.iter()
        .skip(1)
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--json")
}

/// Arguments that parse.
enum Parsed {
    Command(Cli),
    /// Help or the version, which was asked for.
    Printed(String),
}

fn parse(args: Vec<String>, build: &Build) -> Result<Parsed, Failure> {
    if let Some(help) = commands::recursive_help(&args) {
        return help.map(Parsed::Printed).map_err(|error| usage(&error));
    }
    Cli::command()
        .version(build.to_string())
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches))
        .map(Parsed::Command)
        .or_else(|error| match error.kind() {
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                Ok(Parsed::Printed(error.to_string()))
            }
            _ => Err(usage(&error)),
        })
}

/// What to do about a command that opens a Record and was told no Project Scope.
const SCOPE_ADVICE: &str = "Name the Project with --project: where forge-workspaces is in use, `forge-workspaces here` shows the one the current folder belongs to. Pass --no-projects only for work outside every Project; a Record's Project Scope never changes.";

/// Whether the arguments lack the choice between `--project` and `--no-projects`.
fn misses_scope(error: &clap::Error) -> bool {
    let Some(ContextValue::Strings(missing)) = error.get(ContextKind::InvalidArg) else {
        return false;
    };
    error.kind() == ErrorKind::MissingRequiredArgument
        && missing
            .iter()
            .any(|argument| argument.contains("--no-projects"))
}

fn usage(error: &clap::Error) -> Failure {
    let text = error.to_string();
    let text = text.strip_prefix("error: ").unwrap_or(&text).trim_end();
    if misses_scope(error) {
        return Failure::usage(format!("{text}\n\n{SCOPE_ADVICE}"));
    }
    Failure::usage(text)
}
