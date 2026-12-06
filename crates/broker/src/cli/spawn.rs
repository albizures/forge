use super::{Caller, Stopped, text::Source, wait};
use crate::{
    account::Account,
    body,
    failure::{Failure, Word},
    identity::{Session, Vendor, check_operator},
    ids, native,
    paths::{Env, printable, shown},
    trust::{self, Untrusted},
    wire::spawn::{self, Forwarded, Parent, Place, Spawn, SpawnResult, Spawned},
};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
#[command(
    override_usage = "forge-broker spawn <claude|pi> [OPTIONS] -- <claude or pi flags>   (Instructions on standard input)"
)]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag of its own")]
pub(super) struct Args {
    /// What to start
    #[arg(value_parser = parse_vendor, value_name = "claude|pi")]
    vendor: Vendor,

    /// Its Name; generated if omitted
    #[arg(long)]
    name: Option<String>,

    /// Take the Name from the Agent that has it, which is Retired once the new one may run
    #[arg(long, requires = "name")]
    replace: bool,

    /// Its directory; default yours
    #[arg(long, value_name = "PATH")]
    cwd: Option<PathBuf>,

    /// Make the Instructions a plain Message, not a Request
    #[arg(long, conflicts_with = "operator")]
    no_reply: bool,

    /// The vendor's account directory; default yours
    #[arg(long, value_name = "PATH")]
    config_dir: Option<PathBuf>,

    /// The herdr to open the tab in; default yours
    #[arg(long, value_name = "PATH")]
    herdr_socket: Option<PathBuf>,

    /// The herdr workspace to open the tab in; default yours
    #[arg(long, value_name = "ID")]
    workspace: Option<String>,

    /// Start even if the directory is not trusted; it may stop at a dialog
    #[arg(long)]
    skip_trust_check: bool,

    /// Spawn as the Operator (people only)
    #[arg(long)]
    operator: bool,

    #[command(flatten)]
    text: Source,

    /// The vendor's own flags
    #[arg(last = true, value_name = "FLAGS")]
    native: Vec<String>,
}

fn parse_vendor(text: &str) -> Result<Vendor, &'static str> {
    Vendor::parse(text).ok_or("it is claude or pi")
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let vendor = args.vendor;
    let parent = if args.operator {
        check_operator(caller.env)?;
        Parent::Operator
    } else {
        Parent::Agent {
            session: Session::from_env(caller.env)?,
            reply: !args.no_reply,
        }
    };
    let flags = native::check(vendor, &args.native)?;
    let here = caller
        .directory
        .clone()
        .ok_or_else(|| Failure::refused("the current directory cannot be read."))?;
    let directory = directory(args.cwd.as_deref(), &here)?;
    let (herdr, workspace) = herdr(&args, &here, caller)?;
    let account = Account::find(vendor, args.config_dir.as_deref(), &here, caller.env)?;
    let shown_account = shown(&account.directory, caller.env);
    let decides = vendor == Vendor::Pi && flags.decides_trust;
    if !args.skip_trust_check && !decides {
        trust::check(vendor, &account, &directory)
            .map_err(|untrusted| refusal(vendor, untrusted, &account, &directory, caller))?;
    }
    let forwarded = forwarded(caller.env, &here)?;
    let instructions = args.text.read(body::INSTRUCTIONS, caller)?;
    let request = Spawn {
        id: ids::make()?,
        parent,
        vendor,
        name: args.name,
        replace: args.replace,
        directory: utf8("the directory", &directory)?,
        arguments: args.native,
        account: spawn::Account {
            directory: utf8("the account directory", &account.directory)?,
            said: account.said,
        },
        forwarded,
        herdr,
        workspace,
        instructions,
    };
    let mut limits = caller.limits;
    // Until the daemon has given up on it.
    limits.answer += limits.spawn;
    let spawned = caller.client_with(limits)?.call(&request)?;
    print(&request, &spawned, &shown_account, caller)
}

fn print(
    request: &Spawn,
    spawned: &Spawned,
    account: &str,
    caller: &mut Caller<'_>,
) -> Result<(), Stopped> {
    let name = &spawned.name;
    let child = format!(
        "{name} ({}, account {account}) in {}",
        request.vendor.as_str(),
        printable(&request.directory)
    );
    let place = spawned.place.as_ref();
    match spawned.result {
        SpawnResult::Started => {
            let place = place.map_or_else(|| "an unknown tab".to_owned(), shown_place);
            let out = &mut *caller.stdout;
            writeln!(out, "started {child}, {place}")?;
            writeln!(
                out,
                "its Session was seen; that is no proof that it read its Instructions."
            )?;
            if let Some(message) = &spawned.message {
                match &request.parent {
                    Parent::Agent {
                        session,
                        reply: true,
                    } => {
                        writeln!(out, "Instructions are {message} (Request)")?;
                        let wait = wait::long(session.vendor, &message.to_string());
                        writeln!(out, "next: {wait}")?;
                    }
                    Parent::Agent { reply: false, .. } | Parent::Operator => {
                        writeln!(out, "Instructions are {message}")?;
                    }
                }
            }
            Ok(())
        }
        SpawnResult::Uncertain(why) => {
            let instructions = spawned
                .message
                .as_ref()
                .map(|message| format!(" Its Instructions are {message}."))
                .unwrap_or_default();
            let look = match place {
                Some(place) => format!("look at pane {}", printable(&place.pane)),
                None => format!(
                    "look for a tab {name} in workspace {}",
                    printable(&request.workspace)
                ),
            };
            Err(Failure::new(
                Word::Uncertain,
                format!("{child} may be running, but {}.{instructions}", why.told()),
            )
            .next(format!(
                "{look} of {}. forge-broker agents {name} shows whether it was seen later.",
                printable(&request.herdr)
            ))
            .into())
        }
    }
}

pub(super) fn shown_place(place: &Place) -> String {
    format!(
        "tab {}, pane {}",
        printable(&place.tab),
        printable(&place.pane)
    )
}

/// The Child's directory, as the vendor will see it.
fn directory(wanted: Option<&Path>, here: &Path) -> Result<PathBuf, Failure> {
    let directory = wanted.map_or_else(|| here.to_owned(), |wanted| here.join(wanted));
    let shown = printable(&directory.to_string_lossy());
    let found = directory
        .canonicalize()
        .map_err(|error| Failure::refused(format!("{shown} cannot be used ({error}).")))?;
    if !found.is_dir() {
        return Err(Failure::refused(format!("{shown} is no directory.")));
    }
    Ok(found)
}

/// The herdr and the workspace in it. The workspace of one herdr means nothing in another.
fn herdr(args: &Args, here: &Path, caller: &Caller<'_>) -> Result<(String, String), Failure> {
    let variable = |name: &str| {
        caller
            .env
            .get(OsStr::new(name))
            .filter(|value| !value.is_empty())
    };
    let own = variable("HERDR_SOCKET_PATH")
        .map(PathBuf::from)
        .filter(|socket| socket.is_absolute());
    let wanted = args.herdr_socket.as_ref().map(|socket| here.join(socket));
    let in_own = wanted.is_none() || wanted == own;
    let socket = wanted.or(own).ok_or_else(|| {
        Failure::refused(
            "no herdr is known: HERDR_SOCKET_PATH is not set. Give --herdr-socket and --workspace.",
        )
    })?;
    let workspace = match &args.workspace {
        Some(workspace) => workspace.clone(),
        None => variable("HERDR_WORKSPACE_ID")
            .filter(|_| in_own)
            .and_then(|workspace| workspace.to_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                Failure::refused("no workspace of this herdr is known. Give --workspace.")
            })?,
    };
    Ok((utf8("the herdr socket", &socket)?, workspace))
}

/// Whichever Forge variables the caller has, as it has them, but for a relative broker directory,
/// which is made absolute so that it names the same one in the Child's directory.
fn forwarded(env: &Env, here: &Path) -> Result<BTreeMap<Forwarded, String>, Failure> {
    let mut forwarded = BTreeMap::new();
    for variable in Forwarded::ALL {
        let Some(value) = env.get(OsStr::new(variable.variable())) else {
            continue;
        };
        let mut value = PathBuf::from(value);
        if variable == Forwarded::BrokerDirectory && !value.as_os_str().is_empty() {
            value = here.join(value);
        }
        forwarded.insert(variable, utf8(variable.variable(), &value)?);
    }
    Ok(forwarded)
}

/// A path as the UTF-8 text that goes into a message to herdr, which takes text.
fn utf8(what: &str, path: &Path) -> Result<String, Failure> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| Failure::refused(format!("{what} is not UTF-8 text.")))
}

fn refusal(
    vendor: Vendor,
    untrusted: Untrusted,
    account: &Account,
    directory: &Path,
    caller: &Caller<'_>,
) -> Failure {
    let vendor = match vendor {
        Vendor::Claude => "Claude",
        Vendor::Pi => "Pi",
    };
    let directory = printable(&directory.to_string_lossy());
    let message = match untrusted {
        Untrusted::NotSaid => format!(
            "{directory} is not trusted by {vendor} in {}.",
            shown(&account.directory, caller.env)
        ),
        Untrusted::Unreadable(reason) => format!(
            "whether {vendor} trusts {directory} cannot be read in {} ({reason}).",
            shown(&account.trust, caller.env)
        ),
    };
    Failure::refused(message).next(format!(
        "tell your user, who can trust it by starting {vendor} there once."
    ))
}
