//! `forge-crew start`: the CLI checks, the daemon reserves the Start and signs its token, the CLI
//! launches the Agent in the Caller's own environment and settles the Start (ADR-0002).
pub(super) mod up;

use super::{Caller, Stopped, show};
use crate::{
    account::Account,
    config::Config,
    failure::{Failure, Word},
    headless::{self, Became},
    herdr::tab::{self, Choice},
    ids,
    kind::{Kind, Terminal},
    label,
    launcher::{self, InWorkshop, LaunchFile},
    native,
    paths::{self, Env},
    wire::starts::{self, Place, ReportPlace, Reserve, Settle, Settled, Start},
    workshop::{
        Isolation, Workshop,
        checks::{self, Asked},
    },
};
use serde_json::{Map, Value};
use std::{
    ffi::{OsStr, OsString},
    io::Read,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub(super) struct Args {
    /// The Agent Kind to start
    #[arg(value_enum)]
    kind: Kind,
    /// The Agent's Label: short, lowercase letters, digits and dashes
    #[arg(long)]
    label: String,
    /// The Agent's working folder [default: the current folder]
    #[arg(long, value_name = "FOLDER")]
    cwd: Option<PathBuf>,
    /// How the Agent is shown
    #[arg(long, value_enum, default_value = "herdr")]
    terminal: Terminal,
    /// Where the Agent runs: on the host, or in a workshop the Operator made
    #[arg(
        long,
        value_name = "none|workshop:<name>",
        default_value = "none",
        value_parser = clap::builder::ValueParser::new(str::parse::<Isolation>)
    )]
    isolation: Isolation,
    #[arg(
        long,
        value_name = "PATH",
        help = "The herdr to open the tab in [default: yours, HERDR_SOCKET_PATH]"
    )]
    herdr_socket: Option<PathBuf>,
    #[arg(
        long,
        value_name = "ID",
        help = "The herdr workspace to open the tab in [default: yours, HERDR_WORKSPACE_ID, if the herdr is yours]"
    )]
    workspace: Option<String>,
    /// The Agent's first prompt [default: none]
    #[arg(long, value_name = "TEXT", conflicts_with = "prompt_file")]
    prompt: Option<String>,
    /// Read the first prompt from a file, or from standard input with -
    #[arg(long, value_name = "PATH|-")]
    prompt_file: Option<PathBuf>,
    /// Act as this Principal, which crew issued before and no Running Agent acts as
    #[arg(long = "as", value_name = "PRINCIPAL")]
    principal: Option<String>,
    #[arg(
        long,
        value_name = "FOLDER",
        help = "The Kind's account folder [default: CLAUDE_CONFIG_DIR or PI_CODING_AGENT_DIR, else the Kind's own]"
    )]
    account: Option<PathBuf>,
    /// Start even if the account has not trusted the working folder; the Agent may then stop at
    /// a trust prompt nobody sees
    #[arg(long)]
    skip_trust_check: bool,
    /// The Kind's own flags, after --. They are stored and shown, and stay in shell history. A
    /// prompt, a print or non-interactive flag, or a key is refused; write the value of a flag
    /// crew does not know as --flag=value
    #[arg(last = true, value_name = "NATIVE FLAGS")]
    native_flags: Vec<String>,
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let start = begin(args, caller)?;
    report(&start, caller)
}

/// Checks, reserves, launches and settles one Start, and returns it as stored. A failure means
/// either that no Start exists, or that its Agent may run where crew could not record.
fn begin(args: &Args, caller: &Caller<'_>) -> Result<Start, Failure> {
    // The checks, before any Start exists.
    label::check(&args.label)?;
    let flags = native::check(args.kind, &args.native_flags)?;
    let working_folder = working_folder(args, caller)?;
    isolation(args, caller)?;
    let here = caller.absolute(Path::new("."))?;
    let herdr = match args.terminal {
        Terminal::Herdr => {
            let choice = Choice::of(
                args.herdr_socket.as_deref(),
                args.workspace.as_deref(),
                &here,
                caller.env,
            )?;
            choice.check(&caller.limits)?;
            Some(choice)
        }
        Terminal::Headless => None,
    };
    let account = Account::find(args.kind, args.account.as_deref(), &here, caller.env);
    if !args.skip_trust_check && !flags.decide_trust {
        account.check_trust(args.kind, &working_folder, caller.env)?;
    }
    let account_folder = account
        .chosen
        .as_deref()
        .map(|folder| {
            folder.to_str().map(str::to_owned).ok_or_else(|| {
                Failure::refused(format!(
                    "the account folder {} cannot be carried as text.",
                    paths::printable(&folder.to_string_lossy())
                ))
            })
        })
        .transpose()?;
    let prompt = prompt(args, caller)?;
    let directory = paths::directory(caller.env)
        .ok_or_else(|| Failure::refused(paths::NO_DIRECTORY))
        .and_then(|directory| caller.absolute(&directory))?;
    let config = Config::read(&directory)?;
    let workshop = workshop(
        args,
        caller,
        &working_folder,
        &account,
        &config,
        herdr.as_ref(),
    )?;
    let client = caller.client()?;

    let reserved = client.call(&Reserve {
        request_key: ids::uuid()?,
        kind: args.kind,
        label: args.label.clone(),
        terminal: args.terminal,
        workshop: workshop.as_ref().map(|workshop| workshop.name.clone()),
        working_folder: text(&working_folder)?,
        native_flags: args.native_flags.clone(),
        account_folder: account_folder.clone(),
        principal: args.principal.clone(),
        caller: asking(caller),
    })?;
    let start = reserved.start;
    // Found again after a lost answer, it may have been launched already: never launch it twice.
    if start.state != starts::State::Reserved || start.place != Place::default() {
        return Ok(start);
    }

    let became = match launch(
        args,
        caller,
        herdr.as_ref(),
        workshop.as_ref().map(|workshop| (workshop, &config)),
        &directory,
        &working_folder,
        &prompt,
        &start,
        &reserved.token,
        account_folder.as_deref(),
    ) {
        Ok(became) => became,
        // Nothing ran: the Start fails with the reason.
        Err(Launched::Not(failure)) => Became {
            state: Settled::Failed,
            reason: Some(failure.message),
        },
        Err(Launched::Unrecorded(failure)) => {
            return Err(Failure::new(
                Word::Uncertain,
                format!(
                    "{} may be running, but crew could not record where: {}",
                    start.id, failure.message
                ),
            )
            .hint(format!("forge-crew show {}", start.id)));
        }
    };
    client.call(&Settle {
        start: start.id.clone(),
        state: became.state,
        reason: became.reason,
    })
}

/// What the Isolation asks of the Caller's side: on the host, the Kind on `PATH` (in a workshop,
/// it must be on `PATH` inside instead).
fn isolation(args: &Args, caller: &Caller<'_>) -> Result<(), Failure> {
    match args.isolation {
        Isolation::None => {
            let path = caller.env.get(OsStr::new("PATH")).map(OsString::as_os_str);
            if args.kind.find(path).is_none() {
                return Err(launcher::kind_missing(args.kind));
            }
        }
        Isolation::Workshop(_) => {}
    }
    Ok(())
}

/// For a workshop, its checks (with a tunnel to the herdr for a tab), and the workshop ready to start an Agent in.
fn workshop(
    args: &Args,
    caller: &Caller<'_>,
    working_folder: &Path,
    account: &Account,
    config: &Config,
    herdr: Option<&Choice>,
) -> Result<Option<Workshop>, Failure> {
    let Isolation::Workshop(name) = &args.isolation else {
        return Ok(None);
    };
    checks::check(&Asked {
        name,
        kind: args.kind,
        working_folder,
        account_folder: account.chosen.as_deref(),
        config,
        herdr_socket: herdr.map(|choice| Path::new(&choice.socket)),
        env: caller.env,
        wait: caller.limits.workshop,
    })
    .map(Some)
}

/// Why a launch went no further.
enum Launched {
    /// Before anything ran.
    Not(Failure),
    /// After the Agent may have started, with its Place handle unrecorded.
    Unrecorded(Failure),
}

#[expect(
    clippy::too_many_arguments,
    reason = "what a launch needs, each taken once from the command"
)]
fn launch(
    args: &Args,
    caller: &Caller<'_>,
    herdr: Option<&Choice>,
    workshop: Option<(&Workshop, &Config)>,
    directory: &Path,
    working_folder: &Path,
    prompt: &str,
    start: &Start,
    token: &str,
    account_folder: Option<&str>,
) -> Result<Became, Launched> {
    let launcher = launcher::link(directory, args.kind).map_err(Launched::Not)?;
    let mut agent = vec![
        ("FORGE_IDENTITY", token),
        ("FORGE_CREW_LABEL", start.label.as_str()),
        ("FORGE_CREW_START", start.id.as_str()),
    ];
    // The account chosen, over the Caller's own.
    if let Some(folder) = account_folder {
        agent.push((args.kind.account_variable(), folder));
    }
    // A workshop gets, by name, the Agent's variables, the Profile and the config's own.
    if let Some((_, config)) = workshop {
        for (name, value) in &config.workshop_env {
            agent.push((name.as_str(), value.as_str()));
        }
    }
    let in_workshop = workshop.map(|(workshop, config)| InWorkshop {
        name: workshop.name.clone(),
        project: workshop.project.clone(),
        program: workshop.program.clone(),
        forward: forwarded(&agent, args.terminal, config, caller.env),
    });
    let launch_file = LaunchFile {
        kind: args.kind,
        terminal: args.terminal,
        working_folder: working_folder.to_owned(),
        native_flags: args.native_flags.clone(),
        prompt: prompt.to_owned(),
        workshop: in_workshop,
    }
    .write(directory, &start.id)
    .map_err(Launched::Not)?;
    let client = caller.client().map_err(Launched::Unrecorded)?;
    let report = |place: Place| {
        client
            .call(&ReportPlace {
                start: start.id.clone(),
                place,
            })
            .map(drop)
    };
    if let Some(choice) = herdr {
        let host = workshop.is_none().then_some(directory);
        let env = tab_env(&agent, args.kind, caller.env, host);
        return tab::launch(
            &tab::Launch {
                choice,
                kind: args.kind,
                label: &start.label,
                working_folder: &start.working_folder,
                launcher: &launcher,
                file: &launch_file,
                env,
                limits: &caller.limits,
            },
            report,
        )
        .map_err(Launched::Not);
    }
    let mut env: Vec<(OsString, OsString)> = caller
        .env
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    env.extend(
        agent
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value))),
    );
    headless::launch(
        &headless::Launch {
            directory,
            start: &start.id,
            launcher: &launcher,
            file: &launch_file,
            env,
            at_once: caller.limits.at_once,
            workshop: workshop.map(|(workshop, _)| headless::WorkshopLaunch {
                place: Place {
                    workshop_program: Some(workshop.program.to_string_lossy().into_owned()),
                    project_folder: Some(workshop.project.to_string_lossy().into_owned()),
                    ..Place::default()
                },
                wait: caller.limits.launch,
            }),
        },
        report,
    )
    .map_err(Launched::Unrecorded)
}

/// The names of the variables a workshop Agent gets, whose values are in the launcher's
/// environment: the Agent's own, the account variable chosen and the config's, headless
/// `FORGE_PROFILE` when the Caller has it, and in a herdr tab those herdr gives its pane, so that
/// herdr knows the Agent inside. A workshop's herdr tab holds none of the Caller's Forge
/// variables, so there is no `FORGE_PROFILE` to forward.
fn forwarded(
    agent: &[(&str, &str)],
    terminal: Terminal,
    config: &Config,
    env: &Env,
) -> Vec<String> {
    let mut names: Vec<String> = agent.iter().map(|(name, _)| (*name).to_owned()).collect();
    match terminal {
        Terminal::Headless if env.contains_key(OsStr::new("FORGE_PROFILE")) => {
            names.push("FORGE_PROFILE".to_owned());
        }
        Terminal::Headless => {}
        Terminal::Herdr => names.extend(HERDR_VARIABLES.map(str::to_owned)),
    }
    for (name, _) in &config.workshop_env {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names.dedup();
    names
}

/// What herdr gives the pane it runs the launcher in.
const HERDR_VARIABLES: [&str; 3] = ["HERDR_ENV", "HERDR_SOCKET_PATH", "HERDR_PANE_ID"];

/// The Forge variables a host Agent gets from its Caller, as the Tool Contract allows.
const FORGE_FORWARDED: [&str; 2] = ["FORGE_HOME", "FORGE_PROFILE"];

/// What a tab's environment gets: the Agent's variables (with any account folder chosen) and the
/// Kind's account variable as the Caller has it. A host tab, given crew's directory, also gets
/// `FORGE_HOME` and `FORGE_PROFILE` as the Caller has them, and `FORGE_CREW_DIR` made absolute if
/// the Caller set it; no other Tool's variable. herdr takes text, so a value that is not UTF-8 is
/// left out.
fn tab_env(
    agent: &[(&str, &str)],
    kind: Kind,
    env: &Env,
    host: Option<&Path>,
) -> Map<String, Value> {
    let mut tab = Map::new();
    for (name, value) in env {
        let (Some(name), Some(value)) = (name.to_str(), value.to_str()) else {
            continue;
        };
        if name == kind.account_variable() || (host.is_some() && FORGE_FORWARDED.contains(&name)) {
            tab.insert(name.to_owned(), value.into());
        }
    }
    if let Some(directory) = host
        && env.contains_key(OsStr::new("FORGE_CREW_DIR"))
        && let Some(directory) = directory.to_str()
    {
        tab.insert("FORGE_CREW_DIR".to_owned(), directory.into());
    }
    for (name, value) in agent {
        tab.insert((*name).to_owned(), (*value).into());
    }
    tab
}

/// Prints the Start and its State. A Start that failed, or may not run, is a failure.
fn report(start: &Start, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let reason = start.reason.as_deref().unwrap_or("crew was not told why");
    match start.state {
        starts::State::Failed => Err(Failure::new(
            Word::Failed,
            format!("{} failed, and nothing of it runs: {reason}.", start.id),
        )
        .hint(format!("forge-crew show {}", start.id))
        .into()),
        starts::State::Uncertain | starts::State::Reserved => Err(Failure::new(
            Word::Uncertain,
            format!(
                "{} may be running, but crew cannot tell: {reason}.",
                start.id
            ),
        )
        .hint(format!("forge-crew show {}", start.id))
        .into()),
        _ => caller.show(
            &starts::Shown {
                start: start.clone(),
            },
            || {
                format!(
                    "{} {} in {}\n",
                    start.id,
                    start.state.name(),
                    show::place(start)
                )
            },
        ),
    }
}

/// The working folder: `--cwd`, else the current folder. It must be a folder that exists.
fn working_folder(args: &Args, caller: &Caller<'_>) -> Result<PathBuf, Failure> {
    let given = caller.absolute(args.cwd.as_deref().unwrap_or(Path::new(".")))?;
    let missing = |why: String| {
        Failure::new(
            Word::FolderMissing,
            format!(
                "the working folder {} {why}.",
                paths::shown(&given, caller.env)
            ),
        )
    };
    let folder = given
        .canonicalize()
        .map_err(|error| missing(format!("cannot be found ({error})")))?;
    if !folder.is_dir() {
        return Err(missing("is no folder".to_owned()));
    }
    Ok(folder)
}

/// The first prompt, exactly as given: `--prompt`, a file or standard input, else none.
fn prompt(args: &Args, caller: &Caller<'_>) -> Result<String, Failure> {
    let unreadable = |error: &dyn std::fmt::Display| {
        Failure::refused(format!("the prompt cannot be read ({error})."))
    };
    if let Some(prompt) = &args.prompt {
        return Ok(prompt.clone());
    }
    match args.prompt_file.as_deref() {
        None => Ok(String::new()),
        Some(path) if path == Path::new("-") => {
            let mut prompt = String::new();
            std::io::stdin()
                .read_to_string(&mut prompt)
                .map_err(|error| unreadable(&error))?;
            Ok(prompt)
        }
        Some(path) => {
            std::fs::read_to_string(caller.absolute(path)?).map_err(|error| unreadable(&error))
        }
    }
}

/// Who asks, as the environment says: its token, and whether it is an agent with which vendor
/// Session. The daemon decides what Caller that is.
fn asking(caller: &Caller<'_>) -> starts::Asking {
    let var = |name: &str| {
        caller
            .env
            .get(OsStr::new(name))
            .and_then(|value| value.to_str())
    };
    let agent = var("AI_AGENT");
    let session = agent
        .and_then(|agent| {
            if agent == "pi" {
                var("PI_SESSION_ID")
            } else if agent.starts_with("claude-code_") {
                var("CLAUDE_CODE_SESSION_ID")
            } else {
                None
            }
        })
        .filter(|session| {
            (1..=128).contains(&session.len())
                && session
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
        .map(str::to_owned);
    starts::Asking {
        token: var("FORGE_IDENTITY")
            .filter(|token| !token.is_empty())
            .map(str::to_owned),
        agent: caller.env.contains_key(OsStr::new("AI_AGENT")),
        session,
    }
}

fn text(path: &Path) -> Result<String, Failure> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        Failure::new(
            Word::FolderMissing,
            format!(
                "the working folder {} cannot be carried as text.",
                paths::printable(&path.to_string_lossy())
            ),
        )
    })
}
