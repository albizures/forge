//! forgeup, the optional Forge Tool Manager.
//!
//! [`run`] is the one command entry point. It takes everything a command may
//! depend on explicitly, so nothing below it reads the process environment.

mod doctor;
mod home;
mod install;
mod key;
mod lifecycle;
mod list;
mod lock;
mod logs;
mod pin;
mod profile;
mod profiles;
mod readiness;
mod refusal;
mod remove;
mod rollback;
pub mod service;
mod shim;
mod status;
mod unpin;

pub use home::ForgeHome;
pub use profile::ProfileName;
pub use shim::{SHIM_MARKER, shim_text, write_shim};

use clap::{Parser, Subcommand};
use lifecycle::Action;
use service::ServiceManager;
use std::{ffi::OsString, io::Write, path::PathBuf, time::Duration};

/// The process environment forgeup reads, captured once by the binary.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Environment {
    /// `HOME`: the default Forge Home is `$HOME/.local/share/forge`.
    pub home: Option<PathBuf>,
    /// `USER`.
    pub user: Option<OsString>,
    /// `PATH`.
    pub path: Option<OsString>,
    /// `FORGE_HOME`.
    pub forge_home: Option<PathBuf>,
    /// `FORGE_PROFILE`.
    pub forge_profile: Option<OsString>,
}

/// How long forgeup waits for a Tool. Tests shorten these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timing {
    /// How long `start` and `restart` wait for a Tool to be ready.
    pub readiness_deadline: Duration,
    /// The pause between two readiness polls.
    pub poll_interval: Duration,
    /// The timeout of one status request.
    pub status_timeout: Duration,
    /// The timeout of one identity query.
    pub identity_timeout: Duration,
}

impl Default for Timing {
    /// The production settings.
    fn default() -> Self {
        Self {
            readiness_deadline: Duration::from_secs(120),
            poll_interval: Duration::from_millis(200),
            status_timeout: Duration::from_secs(2),
            identity_timeout: Duration::from_secs(5),
        }
    }
}

/// Exit code of a command that succeeded.
pub const SUCCESS: i32 = 0;
/// Exit code of a command that failed.
pub const FAILURE: i32 = 1;
/// Exit code of a usage error (clap's own).
pub const USAGE: i32 = 2;

#[derive(Debug, Parser)]
#[command(
    name = "forgeup",
    about = "The optional Forge Tool Manager: installs Tools and runs them in Profiles"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Copy a locally built Tool into Forge Home. Never pins.
    ///
    /// The binary must be named `forge-<name>` after the Tool Name its `contract identity`
    /// reports, and implement Tool Contract 1. The build is keyed `<version>+<commit12>`, or
    /// `<version>+<commit12>.dirty-<sha256 12>` for a dirty build. Installing a key that is
    /// already installed changes nothing.
    Install {
        /// The Tool's binary.
        path: PathBuf,
    },
    /// List each installed Tool's builds, with the Profiles that pin them or hold them as
    /// `.previous`.
    List {
        /// Print `[{tool, key, identity, pinned_by, previous_in}]`.
        #[arg(long)]
        json: bool,
    },
    /// Point a Profile at an installed build. `forge-<tool>` then runs it in that Profile.
    ///
    /// The key is a full key or a prefix of exactly one installed key. The Default Profile is
    /// created if needed; any other Profile must exist. The pin it replaces becomes
    /// `forge-<tool>.previous`, for `rollback`. Never touches shims, units or a running daemon:
    /// a running instance keeps its build until `forgeup restart`.
    Pin {
        /// The Tool's name.
        tool: String,
        /// The build's key, or a unique prefix of it.
        key: String,
        /// The Profile [default: `FORGE_PROFILE` if set and nonempty, else `default`].
        #[arg(long)]
        profile: Option<String>,
    },
    /// Take a Tool out of a Profile: delete its pin and previous pin, keep its data.
    ///
    /// Refuses while the instance runs or is enabled: `forgeup stop` it first. `status` then
    /// shows the data as "data without a pin", and a later `pin` adopts it. Once no Profile pins
    /// a build, `remove` can delete it.
    Unpin {
        /// The Tool's name.
        tool: String,
        /// The Profile [default: `FORGE_PROFILE` if set and nonempty, else `default`].
        #[arg(long)]
        profile: Option<String>,
    },
    /// Delete an installed build that no Profile pins.
    ///
    /// The key is a full key or a prefix of exactly one installed key. `.previous` links to the
    /// build are deleted, so those Profiles lose Rollback. Removing a Tool's last build also
    /// removes its shim and service template, and refuses while any of its instances is enabled.
    Remove {
        /// The Tool's name.
        tool: String,
        /// The build's key, or a unique prefix of it.
        key: String,
    },
    /// Create, clone, delete and list Profiles.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Start a Tool in a Profile, or every Tool it pins, and wait until each is ready.
    ///
    /// Ready means the daemon answers its status query with the pinned build's identity and a
    /// start time after the command began. A daemon that exits 8 needs an operator; one still
    /// starting at the deadline is left running. Starting a running Tool changes nothing.
    /// Never pins: a Tool the Profile doesn't pin fails.
    Start(Lifecycle),
    /// Stop a Tool in a Profile, or every Tool it pins. It won't start at login again.
    Stop(Lifecycle),
    /// Restart a running Tool in a Profile, or every Tool it pins, onto its pinned build, and
    /// wait until each is ready. A Tool that isn't running fails: use `forgeup start`.
    Restart(Lifecycle),
    /// Check the setup and grade each check ok, warn or fail. Never repairs anything and
    /// takes no lock. Exits 1 when a check fails; warnings alone exit 0.
    Doctor {
        /// Print `[{check, grade, detail}]`.
        #[arg(long)]
        json: bool,
    },
    /// Undo an upgrade: put back the build the Profile pinned before, and the newest store
    /// backup it can open.
    ///
    /// Needs `forge-<tool>.previous` with its build still installed. Stops the instance, has
    /// the previous build run `contract restore`, then makes it the pin again; `.previous` is
    /// gone after. An enabled instance is started again, with the readiness wait; a disabled
    /// one stays stopped. If restore fails, nothing changes except that the instance is
    /// stopped.
    Rollback {
        /// The Tool's name.
        tool: String,
        /// The Profile [default: `FORGE_PROFILE` if set and nonempty, else `default`].
        #[arg(long)]
        profile: Option<String>,
    },
    /// Show each Tool in each Profile: its pin, its state, the build it runs, "restart
    /// pending", "not answering", "rollback available" and "data without a pin".
    ///
    /// Takes no lock, and exits 0 whatever the daemons' states.
    Status {
        /// Only this Tool [default: every Tool].
        tool: Option<String>,
        /// Only this Profile [default: every Profile].
        #[arg(long)]
        profile: Option<String>,
        /// Print `[{profile, tool, pinned, previous, state, exit, restarts, enabled,
        /// running: {identity, started} | null}]`.
        #[arg(long)]
        json: bool,
    },
    /// Show the logs of one Tool in one Profile, of a whole Profile, or of everything.
    Logs {
        /// Only this Tool [default: every Tool].
        tool: Option<String>,
        /// Only this Profile [default: every Profile].
        #[arg(long)]
        profile: Option<String>,
        /// Keep writing new lines as they come.
        #[arg(long)]
        follow: bool,
        /// How many of the last lines to show [default: the service manager's].
        #[arg(long)]
        lines: Option<usize>,
    },
}

#[derive(Debug, Subcommand)]
enum ProfileCommand {
    /// Create a Profile: empty, or a copy of another one's pins and data.
    ///
    /// The name matches `[a-z][a-z0-9-]*`, is at most 32 bytes, and isn't `default`. A copy
    /// takes the source's `forge-<tool>` links (never `.previous`, so it starts with no
    /// Rollback) and each Tool's data directory, and refuses while a source daemon runs.
    Create {
        /// The new Profile's name.
        name: String,
        /// The Profile to copy.
        #[arg(long, value_name = "PROFILE")]
        from: Option<String>,
    },
    /// Delete a Profile and all its data, without a prompt.
    ///
    /// Refuses `default`, and a Profile with a running or enabled instance.
    Delete {
        /// The Profile's name.
        name: String,
    },
    /// List each Profile's Tools, pinned keys and running count. `*` marks the Profile
    /// `FORGE_PROFILE` selects if it is set and nonempty, else `default`.
    List {
        /// Print `[{profile, selected, tools: [{tool, pinned}], running}]`.
        #[arg(long)]
        json: bool,
    },
}

/// The arguments of `start`, `stop` and `restart`.
#[derive(Debug, clap::Args)]
struct Lifecycle {
    /// The Tool's name [default: every Tool the Profile pins, in name order].
    tool: Option<String>,
    /// The Profile [default: `FORGE_PROFILE` if set and nonempty, else `default`].
    #[arg(long)]
    profile: Option<String>,
}

/// What a command runs with.
struct Context<'a> {
    environment: &'a Environment,
    service: &'a dyn ServiceManager,
    timing: &'a Timing,
    stdout: &'a mut dyn Write,
    stderr: &'a mut dyn Write,
}

impl Context<'_> {
    /// The Forge Home the environment names.
    fn home(&self) -> Result<ForgeHome, String> {
        ForgeHome::resolve(
            self.environment.forge_home.as_deref(),
            self.environment.home.as_deref(),
        )
    }

    /// The Forge Home, checked safe to write into.
    fn writable_home(&self) -> Result<ForgeHome, String> {
        let home = self.home()?;
        home.check_writable()?;
        Ok(home)
    }

    /// The Profile a command acts on: `--profile`, else `FORGE_PROFILE` if it is set and
    /// nonempty, else the Default Profile.
    fn selected_profile(&self, flag: Option<&str>) -> Result<ProfileName, String> {
        ProfileName::select(flag, self.environment.forge_profile.as_deref())
    }

    /// Prints a line on stdout.
    fn say(&mut self, line: &str) -> Result<(), String> {
        writeln!(self.stdout, "{line}").map_err(|error| format!("could not write output: {error}"))
    }

    /// Prints a warning on stderr. A warning that can't be written is lost; the command goes on.
    fn warn(&mut self, line: &str) {
        let _ = writeln!(self.stderr, "forgeup: warning: {line}");
    }
}

fn lifecycle(context: &mut Context<'_>, action: Action, args: &Lifecycle) -> Result<(), String> {
    lifecycle::lifecycle(
        context,
        action,
        args.tool.as_deref(),
        args.profile.as_deref(),
    )
}

/// Runs one forgeup command and returns its exit code.
///
/// `args` starts with the program name, as `std::env::args_os` does.
pub fn run<I, T>(
    args: I,
    environment: &Environment,
    service: &dyn ServiceManager,
    timing: &Timing,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    match Cli::try_parse_from(args) {
        Ok(Cli { command }) => {
            let mut context = Context {
                environment,
                service,
                timing,
                stdout,
                stderr,
            };
            let result = match command {
                Command::Install { path } => install::install(&mut context, &path),
                Command::List { json } => list::list(&mut context, json),
                Command::Pin { tool, key, profile } => {
                    pin::pin(&mut context, &tool, &key, profile.as_deref())
                }
                Command::Unpin { tool, profile } => {
                    unpin::unpin(&mut context, &tool, profile.as_deref())
                }
                Command::Remove { tool, key } => remove::remove(&mut context, &tool, &key),
                Command::Profile { command } => match command {
                    ProfileCommand::Create { name, from } => {
                        profiles::create(&mut context, &name, from.as_deref())
                    }
                    ProfileCommand::Delete { name } => profiles::delete(&mut context, &name),
                    ProfileCommand::List { json } => profiles::list(&mut context, json),
                },
                Command::Start(args) => lifecycle(&mut context, Action::Start, &args),
                Command::Stop(args) => lifecycle(&mut context, Action::Stop, &args),
                Command::Restart(args) => lifecycle(&mut context, Action::Restart, &args),
                Command::Doctor { json } => doctor::doctor(&mut context, json),
                Command::Rollback { tool, profile } => {
                    rollback::rollback(&mut context, &tool, profile.as_deref())
                }
                Command::Status {
                    tool,
                    profile,
                    json,
                } => status::status(&mut context, tool.as_deref(), profile.as_deref(), json),
                Command::Logs {
                    tool,
                    profile,
                    follow,
                    lines,
                } => logs::logs(
                    &mut context,
                    tool.as_deref(),
                    profile.as_deref(),
                    follow,
                    lines,
                ),
            };
            match result {
                Ok(()) => SUCCESS,
                Err(message) => {
                    let _ = writeln!(context.stderr, "forgeup: {message}");
                    FAILURE
                }
            }
        }
        Err(error) => {
            let (out, code): (&mut dyn Write, i32) = if error.use_stderr() {
                (stderr, USAGE)
            } else {
                (stdout, SUCCESS)
            };
            if write!(out, "{}", error.render()).is_err() {
                return FAILURE;
            }
            code
        }
    }
}
